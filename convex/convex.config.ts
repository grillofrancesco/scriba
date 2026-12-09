import { defineApp } from "convex/server";
import { v } from "convex/values";
import betterAuth from "@convex-dev/better-auth/convex.config";

const app = defineApp({
  env: {
    // Comma-separated origins of the websites allowed to receive a sign-in
    // (e.g. "http://localhost:3010"). See convex/signIn.ts.
    WEB_ORIGINS: v.optional(v.string()),
  },
});
app.use(betterAuth);

export default app;
