import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useMutation } from "convex/react";
import { useState } from "react";
import { api } from "@convex/_generated/api";

export const Route = createFileRoute("/_authed/join/$token")({
  component: Join,
});

function Join() {
  const { token } = Route.useParams();
  const join = useMutation(api.notes.joinWithShareLink);
  const navigate = useNavigate();
  const [error, setError] = useState<string | null>(null);
  const accept = async () => {
    try {
      const { uuid } = await join({ token });
      navigate({ to: "/notes/$uuid", params: { uuid } });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <div className="page center">
      <div className="card narrow">
        <h1>Shared note</h1>
        <p className="muted">Someone invited you to a Scriba note. It will appear on all your devices.</p>
        <button className="btn primary" onClick={accept}>Add to my notes</button>
        {error ? <p className="error">{error}</p> : null}
      </div>
    </div>
  );
}
