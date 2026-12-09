// Last-write-wins merge of the server's note list into the local notes.
// Port of merge_remote in apps/desktop/src/app.rs; pure, so it is unit-tested.

import type { Note, RemoteNote } from "./model";

export type MergeResult = {
  /** Notes to insert or update in SQLite. */
  writes: Note[];
  /** Rows to delete from SQLite. */
  deletes: string[];
  /** Local versions newer than the server's: push them again. */
  pushes: Note[];
};

export function mergeRemote(locals: Note[], remote: RemoteNote[]): MergeResult {
  const byUuid = new Map(locals.map((n) => [n.uuid, n]));
  const seen = new Set<string>();
  const out: MergeResult = { writes: [], deletes: [], pushes: [] };

  for (const r of remote) {
    seen.add(r.uuid);
    const l = byUuid.get(r.uuid);

    if (!l) {
      if (r.deletedAt === null) {
        out.writes.push({
          uuid: r.uuid,
          title: r.title,
          content: r.content,
          author: r.authorName,
          role: r.role,
          createdAt: r.createdAt,
          updatedAt: r.updatedAt,
          deleted: false,
          dirty: false,
          remote: true,
        });
      }
      continue;
    }

    const n: Note = { ...l, remote: true, role: r.role, author: r.authorName };
    if (r.updatedAt > l.updatedAt) {
      // server newer
      if (r.deletedAt !== null) {
        out.deletes.push(r.uuid);
        continue;
      }
      n.content = r.content;
      n.title = r.title;
      n.updatedAt = r.updatedAt;
      n.dirty = false;
      n.deleted = false;
    } else if (r.updatedAt < l.updatedAt) {
      // local newer: push it (again) unless a push is already pending
      if (!n.dirty) {
        n.dirty = true;
        out.pushes.push(n);
      }
    } else {
      // same clock: the server copy wins, like in notes:upsert
      if (r.deletedAt !== null) {
        out.deletes.push(r.uuid);
        continue;
      }
      n.content = r.content;
      n.title = r.title;
      n.deleted = false;
      n.dirty = false;
    }
    if (!sameNote(n, l)) out.writes.push(n);
  }

  // notes the server no longer lists for us (unshared / hard-deleted)
  for (const l of locals) {
    if (l.remote && !l.dirty && !seen.has(l.uuid)) out.deletes.push(l.uuid);
  }
  return out;
}

function sameNote(a: Note, b: Note): boolean {
  return (
    a.uuid === b.uuid &&
    a.title === b.title &&
    a.content === b.content &&
    a.author === b.author &&
    a.role === b.role &&
    a.createdAt === b.createdAt &&
    a.updatedAt === b.updatedAt &&
    a.deleted === b.deleted &&
    a.dirty === b.dirty &&
    a.remote === b.remote
  );
}
