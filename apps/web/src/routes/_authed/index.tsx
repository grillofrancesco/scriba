import { createFileRoute, Link } from "@tanstack/react-router";
import { useQuery } from "convex/react";
import { api } from "@convex/_generated/api";
import { relativeTime } from "@/lib/time";
import { useNow } from "@/lib/useNow";
import { SyncBadge } from "@/components/SyncBadge";

export const Route = createFileRoute("/_authed/")({
  component: NotesList,
});

function preview(content: string) {
  return content
    .split("\n")
    .slice(1)
    .join(" ")
    .replace(/[#*_`>~\[\]]|\(.*?\)|^\s*[-+]\s/g, "")
    .trim()
    .slice(0, 160);
}

function NotesList() {
  const notes = useQuery(api.notes.list, { includeDeleted: false });
  const now = useNow();
  return (
    <div className="page">
      <div className="pagehead">
        <h1>Notes</h1>
        <SyncBadge />
      </div>
      {notes == null ? (
        <p className="muted">Loading…</p>
      ) : notes.length === 0 ? (
        <p className="muted">No notes yet. Write something in the desktop app — it shows up here live.</p>
      ) : (
        <div className="grid">
          {notes.map((n) => (
            <Link key={n.uuid} to="/notes/$uuid" params={{ uuid: n.uuid }} className="card note">
              <div className="note-title">{n.title || "Untitled"}</div>
              <div className="note-preview">{preview(n.content)}</div>
              <div className="note-meta">
                <span>{relativeTime(n.updatedAt, now)}</span>
                {n.role !== "owner" ? <span className="badge">{n.role} · {n.authorName}</span> : null}
              </div>
            </Link>
          ))}
        </div>
      )}
    </div>
  );
}
