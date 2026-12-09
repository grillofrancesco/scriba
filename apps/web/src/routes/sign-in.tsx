import { createFileRoute, redirect } from "@tanstack/react-router";
import { hostedSignInUrl, safeRedirect } from "@/lib/sign-in-url";

// Signing in happens on the hosted page on Convex (convex/signIn.ts);
// this route only sends the browser there.

type Search = { redirect?: string };

export const Route = createFileRoute("/sign-in")({
  validateSearch: (s: Record<string, unknown>): Search => ({
    redirect: typeof s.redirect === "string" ? safeRedirect(s.redirect) : undefined,
  }),
  beforeLoad: ({ context, search }) => {
    const to = search.redirect ?? "/";
    if (context.isAuthenticated) throw redirect({ href: to });
    throw redirect({ href: hostedSignInUrl(to) });
  },
});
