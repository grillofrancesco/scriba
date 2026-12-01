import { ConvexError, v } from "convex/values";
import { internalMutation, mutation, query, type QueryCtx } from "./_generated/server";
import { internal } from "./_generated/api";
import type { Doc, Id } from "./_generated/dataModel";
import { requireUser, currentUser } from "./users";

const MAX_CONTENT = 512 * 1024;

async function membership(ctx: QueryCtx, noteId: Id<"notes">, userId: Id<"users">) {
  return await ctx.db
    .query("noteMembers")
    .withIndex("by_note_user", (q) => q.eq("noteId", noteId).eq("userId", userId))
    .unique();
}

async function serialize(ctx: QueryCtx, note: Doc<"notes">, role: Doc<"noteMembers">["role"]) {
  const author = await ctx.db.get(note.authorId);
  return {
    uuid: note.uuid,
    title: note.title,
    content: note.content,
    updatedAt: note.updatedAt,
    deletedAt: note.deletedAt ?? null,
    role,
    authorName: author?.name ?? null,
    authorEmail: author?.email ?? null,
    createdAt: note._creationTime,
  };
}

/**
 * Every note the current user is a member of, tombstones included
 * (clients need them to delete their local copies).
 *
 * Returns `null` (not `[]`) when the caller isn't authenticated or has no
 * user record yet: an empty list would tell sync clients "you have no notes"
 * and make them drop their local copies.
 */
export const list = query({
  args: { includeDeleted: v.optional(v.boolean()) },
  handler: async (ctx, { includeDeleted }) => {
    const user = await currentUser(ctx);
    if (!user) return null;
    const memberships = await ctx.db
      .query("noteMembers")
      .withIndex("by_user", (q) => q.eq("userId", user._id))
      .collect();
    const out = [];
    for (const m of memberships) {
      const note = await ctx.db.get(m.noteId);
      if (!note) continue;
      if (note.deletedAt && includeDeleted === false) continue;
      out.push(await serialize(ctx, note, m.role));
    }
    out.sort((a, b) => b.updatedAt - a.updatedAt);
    return out;
  },
});

export const get = query({
  args: { uuid: v.string() },
  handler: async (ctx, { uuid }) => {
    const user = await currentUser(ctx);
    if (!user) return null;
    const note = await ctx.db
      .query("notes")
      .withIndex("by_uuid", (q) => q.eq("uuid", uuid))
      .unique();
    if (!note) return null;
    const m = await membership(ctx, note._id, user._id);
    if (!m) return null;
    const members = await ctx.db
      .query("noteMembers")
      .withIndex("by_note", (q) => q.eq("noteId", note._id))
      .collect();
    const memberInfo = [];
    for (const mm of members) {
      const u = await ctx.db.get(mm.userId);
      memberInfo.push({ name: u?.name ?? null, email: u?.email ?? null, role: mm.role });
    }
    return { ...(await serialize(ctx, note, m.role)), members: memberInfo };
  },
});

/**
 * Last-write-wins upsert. The write is applied only if `updatedAt` is newer
 * than the stored one; otherwise the server copy wins and is returned.
 */
export const upsert = mutation({
  args: {
    uuid: v.string(),
    title: v.string(),
    content: v.string(),
    updatedAt: v.number(),
    deleted: v.boolean(),
  },
  handler: async (ctx, args) => {
    const user = await requireUser(ctx);
    if (args.content.length > MAX_CONTENT) throw new ConvexError("Note too large");
    const title = args.title.slice(0, 200);

    const note = await ctx.db
      .query("notes")
      .withIndex("by_uuid", (q) => q.eq("uuid", args.uuid))
      .unique();

    if (!note) {
      if (args.deleted) return { applied: true, updatedAt: args.updatedAt };
      const noteId = await ctx.db.insert("notes", {
        uuid: args.uuid,
        authorId: user._id,
        title,
        content: args.content,
        updatedAt: args.updatedAt,
      });
      await ctx.db.insert("noteMembers", { noteId, userId: user._id, role: "owner" });
      return { applied: true, updatedAt: args.updatedAt };
    }

    const m = await membership(ctx, note._id, user._id);
    if (!m) throw new ConvexError("Not a member of this note");

    if (args.deleted && m.role !== "owner") {
      // Non-owners "deleting" a shared note just leave it.
      await ctx.db.delete(m._id);
      return { applied: true, updatedAt: args.updatedAt };
    }
    if (m.role === "viewer") throw new ConvexError("Read-only note");

    // Ties go to the server copy; clients apply the same rule when merging.
    if (args.updatedAt <= note.updatedAt) {
      return { applied: false, updatedAt: note.updatedAt };
    }
    await ctx.db.patch(note._id, {
      title,
      content: args.content,
      updatedAt: args.updatedAt,
      deletedAt: args.deleted ? args.updatedAt : undefined,
    });
    return { applied: true, updatedAt: args.updatedAt };
  },
});

/** Owner only: returns the invite token (creates it on first call). */
export const createShareLink = mutation({
  args: {
    uuid: v.string(),
    role: v.optional(v.union(v.literal("editor"), v.literal("viewer"))),
  },
  handler: async (ctx, { uuid, role }) => {
    const user = await requireUser(ctx);
    const note = await ctx.db
      .query("notes")
      .withIndex("by_uuid", (q) => q.eq("uuid", uuid))
      .unique();
    if (!note || note.deletedAt) throw new ConvexError("Note not found");
    const m = await membership(ctx, note._id, user._id);
    if (m?.role !== "owner") throw new ConvexError("Only the owner can share");
    const shareRole = role ?? note.shareRole ?? "editor";
    const shareToken = note.shareToken ?? crypto.randomUUID().replace(/-/g, "");
    await ctx.db.patch(note._id, { shareToken, shareRole });
    return { token: shareToken, role: shareRole };
  },
});

export const revokeShareLink = mutation({
  args: { uuid: v.string() },
  handler: async (ctx, { uuid }) => {
    const user = await requireUser(ctx);
    const note = await ctx.db
      .query("notes")
      .withIndex("by_uuid", (q) => q.eq("uuid", uuid))
      .unique();
    if (!note) throw new ConvexError("Note not found");
    const m = await membership(ctx, note._id, user._id);
    if (m?.role !== "owner") throw new ConvexError("Only the owner can revoke");
    await ctx.db.patch(note._id, { shareToken: undefined, shareRole: undefined });
    return null;
  },
});

export const joinWithShareLink = mutation({
  args: { token: v.string() },
  handler: async (ctx, { token }) => {
    const user = await requireUser(ctx);
    const note = await ctx.db
      .query("notes")
      .withIndex("by_shareToken", (q) => q.eq("shareToken", token))
      .unique();
    if (!note || note.deletedAt) throw new ConvexError("Invalid or expired link");
    const existing = await membership(ctx, note._id, user._id);
    if (!existing) {
      await ctx.db.insert("noteMembers", {
        noteId: note._id,
        userId: user._id,
        role: note.shareRole ?? "editor",
      });
    }
    return { uuid: note.uuid };
  },
});

const TOMBSTONE_TTL_MS = 30 * 24 * 60 * 60 * 1000;
const PURGE_BATCH = 100;

/**
 * Hard-deletes tombstones older than 30 days (and their memberships).
 * A device that was offline longer than that and still has the note
 * unchanged simply drops it, since `notes.list` no longer returns it.
 */
export const purgeTombstones = internalMutation({
  args: {},
  returns: v.null(),
  handler: async (ctx) => {
    const cutoff = Date.now() - TOMBSTONE_TTL_MS;
    const old = await ctx.db
      .query("notes")
      .withIndex("by_deletedAt", (q) => q.gt("deletedAt", 0).lt("deletedAt", cutoff))
      .take(PURGE_BATCH);
    for (const note of old) {
      const members = await ctx.db
        .query("noteMembers")
        .withIndex("by_note", (q) => q.eq("noteId", note._id))
        .collect();
      for (const m of members) await ctx.db.delete(m._id);
      await ctx.db.delete(note._id);
    }
    if (old.length === PURGE_BATCH) {
      await ctx.scheduler.runAfter(0, internal.notes.purgeTombstones, {});
    }
    return null;
  },
});
