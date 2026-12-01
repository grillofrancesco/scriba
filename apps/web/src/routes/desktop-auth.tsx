import { createFileRoute } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { authClient } from "@/lib/auth-client";
import { GoogleButton } from "./sign-in";

// Login hand-off for the desktop app (see docs/auth.md):
//   1. the app opens /desktop-auth?port=<loopback port>&state=<nonce>
//   2. the user signs in with Google here (normal Better Auth cookie session)
//   3. we mint a one-time token and redirect to http://127.0.0.1:<port>/callback
//   4. the app exchanges it for its own session token, directly with Convex.

type Search = { port?: number; state?: string };

export const Route = createFileRoute("/desktop-auth")({
  validateSearch: (s: Record<string, unknown>): Search => {
    const port = Number(s.port);
    const state = typeof s.state === "string" && /^[A-Za-z0-9_-]{8,128}$/.test(s.state) ? s.state : undefined;
    return { port: Number.isInteger(port) && port >= 1024 && port <= 65535 ? port : undefined, state };
  },
  component: DesktopAuth,
});

function DesktopAuth() {
  const { port, state } = Route.useSearch();
  const { isAuthenticated } = Route.useRouteContext();
  const [status, setStatus] = useState<"idle" | "sending" | "done" | "error">("idle");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isAuthenticated || !port || !state || status !== "idle") return;
    setStatus("sending");
    authClient.oneTimeToken
      .generate()
      .then((res) => {
        if (res.error || !res.data) throw new Error(res.error?.message ?? "Could not create token");
        const url = new URL(`http://127.0.0.1:${port}/callback`);
        url.searchParams.set("token", res.data.token);
        url.searchParams.set("state", state);
        setStatus("done");
        window.location.replace(url.toString());
      })
      .catch((e) => {
        setStatus("error");
        setError(e instanceof Error ? e.message : String(e));
      });
  }, [isAuthenticated, port, state, status]);

  if (!port || !state) {
    return (
      <div className="page center">
        <div className="card narrow">
          <h1>Desktop sign-in</h1>
          <p className="error">Missing parameters. Start the sign-in from the Scriba desktop app.</p>
        </div>
      </div>
    );
  }

  return (
    <div className="page center">
      <div className="card narrow">
        <h1>Sign in Scriba desktop</h1>
        {!isAuthenticated ? (
          <>
            <p className="muted">Sign in to connect the desktop app to your account.</p>
            <GoogleButton callbackURL={`/desktop-auth?port=${port}&state=${state}`} />
          </>
        ) : status === "error" ? (
          <p className="error">{error}</p>
        ) : (
          <p className="muted">Connecting the desktop app… you can close this tab once it says you're signed in.</p>
        )}
      </div>
    </div>
  );
}
