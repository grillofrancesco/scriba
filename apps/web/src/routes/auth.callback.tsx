import { createFileRoute } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { authClient } from "@/lib/auth-client";
import { hostedSignInUrl, safeRedirect } from "@/lib/sign-in-url";

// The hosted sign-in page (convex/signIn.ts) sends the browser here with a
// one-time token. Verifying it through the /api/auth proxy sets the session
// cookie on this site; a full reload then lets the server see it.

type Search = { token?: string; redirect: string };

export const Route = createFileRoute("/auth/callback")({
  validateSearch: (s: Record<string, unknown>): Search => ({
    token: typeof s.token === "string" && s.token.length > 0 ? s.token : undefined,
    redirect: safeRedirect(s.redirect),
  }),
  component: AuthCallback,
});

function AuthCallback() {
  const { token, redirect } = Route.useSearch();
  const [error, setError] = useState<string | null>(token ? null : "Missing sign-in token.");
  const started = useRef(false);

  useEffect(() => {
    if (!token || started.current) return;
    started.current = true;
    authClient.oneTimeToken
      .verify({ token })
      .then((res) => {
        if (res.error) throw new Error(res.error.message ?? "Could not sign in");
        window.location.replace(redirect);
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [token, redirect]);

  return (
    <div className="page center">
      <div className="card narrow">
        <h1>Signing in…</h1>
        {error ? (
          <>
            <p className="error">{error}</p>
            <a className="btn primary" href={hostedSignInUrl(redirect)}>
              Try again
            </a>
          </>
        ) : (
          <p className="muted">One moment.</p>
        )}
      </div>
    </div>
  );
}
