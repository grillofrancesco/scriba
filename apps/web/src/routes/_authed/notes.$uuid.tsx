import { createFileRoute, Link } from "@tanstack/react-router";
import { useMutation, useQuery } from "convex/react";
import { useState } from "react";
import { api } from "@convex/_generated/api";
import { Markdown } from "@/components/Markdown";
import { SyncBadge } from "@/components/SyncBadge";
import { relativeTime } from "@/lib/time";
import { useNow } from "@/lib/useNow";

export const Route = createFileRoute("/_authed/notes/$uuid")({
  component: NoteView,
});

function NoteView() {
  const { uuid } = Route.useParams();
  const note = useQuery(api.notes.get, { uuid });
  const createLink = useMutation(api.notes.createShareLink);
  const [link, setLink] = useState<string | null>(null);
  const [raw, setRaw] = useState(false);
  const now = useNow();

  if (note === undefined) return <div className="page"><p className="muted">Loading…</p></div>;
  if (note === null) return <div className="page"><p className="muted">Note not found.</p></div>;

  const share = async () => {
    const { token } = await createLink({ uuid });
    const url = `${location.origin}/join/${token}`;
    setLink(url);
    await navigator.clipboard?.writeText(url).catch(() => {});
  };

  return (
    <div className="page">
      <div className="pagehead">
        <Link to="/" className="btn ghost">← All notes</Link>
        <div className="row">
          <SyncBadge />
          <button className="btn ghost" onClick={() => setRaw((r) => !r)}>{raw ? "Rendered" : "Raw"}</button>
          {note.role === "owner" && !note.deletedAt ? (
            <button className="btn ghost" onClick={share}>Share link</button>
          ) : null}
        </div>
      </div>
      {link ? <p className="sharelink">Invite link (copied): <code>{link}</code></p> : null}
      <article className="paper">
        {note.deletedAt ? <p className="error">This note was deleted.</p> : null}
        {raw ? <pre className="raw">{note.content}</pre> : <Markdown source={note.content} />}
      </article>
      <dl className="meta">
        <dt>uuid</dt><dd><code>{note.uuid}</code></dd>
        <dt>author</dt><dd>{note.authorName} ({note.authorEmail})</dd>
        <dt>updated</dt><dd>{relativeTime(note.updatedAt, now)} · {new Date(note.updatedAt).toLocaleString()}</dd>
        <dt>members</dt><dd>{note.members.map((m) => `${m.name ?? m.email} (${m.role})`).join(", ")}</dd>
      </dl>
    </div>
  );
}
