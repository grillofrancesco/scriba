import { defineSchema, defineTable } from "convex/server";
import { v } from "convex/values";

export const roleValidator = v.union(
  v.literal("owner"),
  v.literal("editor"),
  v.literal("viewer"),
);

export default defineSchema({
  // Scriba's own user record, linked to the Better Auth user (which lives in
  // the betterAuth component's tables).
  users: defineTable({
    authId: v.string(),
    email: v.string(),
    name: v.string(),
    image: v.optional(v.string()),
  })
    .index("by_authId", ["authId"])
    .index("by_email", ["email"]),

  notes: defineTable({
    // Client-generated id, shared by every device (local SQLite primary key).
    uuid: v.string(),
    authorId: v.id("users"),
    title: v.string(),
    content: v.string(),
    // Last-write-wins clock: client wall-clock time (ms) of the last edit.
    updatedAt: v.number(),
    // Tombstone: set when the owner deletes the note, so other devices learn it.
    deletedAt: v.optional(v.number()),
    // Secret token of the invite link, if the owner created one.
    shareToken: v.optional(v.string()),
    shareRole: v.optional(roleValidator),
  })
    .index("by_uuid", ["uuid"])
    .index("by_shareToken", ["shareToken"])
    .index("by_deletedAt", ["deletedAt"]),

  noteMembers: defineTable({
    noteId: v.id("notes"),
    userId: v.id("users"),
    role: roleValidator,
  })
    .index("by_user", ["userId"])
    .index("by_note", ["noteId"])
    .index("by_note_user", ["noteId", "userId"]),
});
