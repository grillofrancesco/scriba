import { ConvexError } from "convex/values";
import { mutation, query, type MutationCtx, type QueryCtx } from "./_generated/server";
import { authComponent } from "./auth";

/** The Scriba user for the current request, or null (not signed in / not created yet). */
export async function currentUser(ctx: QueryCtx) {
  const identity = await ctx.auth.getUserIdentity();
  if (!identity) return null;
  return await ctx.db
    .query("users")
    .withIndex("by_authId", (q) => q.eq("authId", identity.subject))
    .unique();
}

export async function requireUser(ctx: QueryCtx) {
  const user = await currentUser(ctx);
  if (!user) throw new ConvexError("Unauthenticated");
  return user;
}

/** Creates or refreshes the Scriba user from the Better Auth profile. */
async function upsertUser(ctx: MutationCtx) {
  const authUser = await authComponent.safeGetAuthUser(ctx);
  if (!authUser) throw new ConvexError("Unauthenticated");
  const authId = authUser._id as string;
  const fields = {
    email: authUser.email,
    name: authUser.name ?? authUser.email,
    image: authUser.image ?? undefined,
  };
  const existing = await ctx.db
    .query("users")
    .withIndex("by_authId", (q) => q.eq("authId", authId))
    .unique();
  if (existing) {
    if (
      existing.email !== fields.email ||
      existing.name !== fields.name ||
      existing.image !== fields.image
    ) {
      await ctx.db.patch(existing._id, fields);
    }
    return existing._id;
  }
  return await ctx.db.insert("users", { authId, ...fields });
}

/** Called by every client right after sign-in. Idempotent. */
export const ensure = mutation({
  args: {},
  handler: async (ctx) => {
    const id = await upsertUser(ctx);
    const user = await ctx.db.get(id);
    return { id, email: user!.email, name: user!.name, image: user!.image ?? null };
  },
});

export const me = query({
  args: {},
  handler: async (ctx) => {
    const user = await currentUser(ctx);
    if (!user) return null;
    return { id: user._id, email: user.email, name: user.name, image: user.image ?? null };
  },
});
