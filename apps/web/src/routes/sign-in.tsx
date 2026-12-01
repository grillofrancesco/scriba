import { createFileRoute, redirect } from "@tanstack/react-router";
import { useState } from "react";
import { authClient } from "@/lib/auth-client";

type Search = { redirect?: string };

export const Route = createFileRoute("/sign-in")({
  validateSearch: (s: Record<string, unknown>): Search => ({
    redirect: typeof s.redirect === "string" && s.redirect.startsWith("/") ? s.redirect : undefined,
  }),
  beforeLoad: ({ context, search }) => {
    if (context.isAuthenticated) throw redirect({ href: search.redirect ?? "/" });
  },
  component: SignIn,
});

export function GoogleButton({ callbackURL }: { callbackURL: string }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const go = async () => {
    setBusy(true);
    setError(null);
    const res = await authClient.signIn.social({ provider: "google", callbackURL });
    if (res.error) {
      setError(res.error.message ?? "Sign-in failed");
      setBusy(false);
    }
  };
  return (
    <>
      <button className="btn primary" onClick={go} disabled={busy}>
        {busy ? "Redirecting…" : "Continue with Google"}
      </button>
      {error ? <p className="error">{error}</p> : null}
    </>
  );
}

function SignIn() {
  const { redirect } = Route.useSearch();
  return (
    <div className="page center">
      <div className="card narrow">
        <h1>Sign in to Scriba</h1>
        <p className="muted">Your notes, synced across devices.</p>
        <GoogleButton callbackURL={redirect ?? "/"} />
      </div>
    </div>
  );
}
