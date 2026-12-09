import { betterAuth, type BetterAuthOptions } from "better-auth/minimal";
import { oneTimeToken } from "better-auth/plugins/one-time-token";
import { createClient, type GenericCtx } from "@convex-dev/better-auth";
import { convex } from "@convex-dev/better-auth/plugins";
import authConfig from "./auth.config";
import { components } from "./_generated/api";
import { env } from "./_generated/server";
import type { DataModel } from "./_generated/dataModel";

/** Origins of the websites allowed to receive a sign-in (`WEB_ORIGINS`). */
export function webOrigins(): string[] {
  return (env.WEB_ORIGINS ?? "")
    .split(",")
    .map((o) => o.trim().replace(/\/+$/, ""))
    .filter(Boolean);
}

export const authComponent = createClient<DataModel>(components.betterAuth);

export const createAuthOptions = (ctx: GenericCtx<DataModel>) =>
  ({
    // Every client signs in here, on the deployment's own .convex.site
    // address (see convex/signIn.ts and docs/architecture.md → Auth).
    baseURL: env.CONVEX_SITE_URL,
    // The website reaches /api/auth/* through its proxy, from its own origin.
    trustedOrigins: webOrigins(),
    database: authComponent.adapter(ctx),
    socialProviders: {
      google: {
        clientId: process.env.GOOGLE_CLIENT_ID as string,
        clientSecret: process.env.GOOGLE_CLIENT_SECRET as string,
      },
    },
    plugins: [
      // The sign-in page hands a short-lived token to the desktop app and
      // the website, which trade it for a session.
      oneTimeToken({ expiresIn: 3 }),
      convex({ authConfig }),
    ],
  }) satisfies BetterAuthOptions;

export const createAuth = (ctx: GenericCtx<DataModel>) =>
  betterAuth(createAuthOptions(ctx));
