// Note model, same fields and rules as the desktop (apps/desktop/src/store.rs).

export type Role = "owner" | "editor" | "viewer";

export type Note = {
  uuid: string;
  title: string;
  content: string;
  author: string | null;
  role: Role;
  createdAt: number;
  /** Last-write-wins clock (ms since epoch). */
  updatedAt: number;
  /** Tombstone waiting to be pushed. */
  deleted: boolean;
  /** Has local changes not yet acknowledged by the server. */
  dirty: boolean;
  /** The server knows this note. */
  remote: boolean;
};

/** One entry of `notes:list` (convex/notes.ts → serialize). */
export type RemoteNote = {
  uuid: string;
  title: string;
  content: string;
  updatedAt: number;
  deletedAt: number | null;
  role: Role;
  authorName: string | null;
  createdAt: number;
};

/** Arguments of `notes:upsert`. */
export type PushNote = {
  uuid: string;
  title: string;
  content: string;
  updatedAt: number;
  deleted: boolean;
};

export function newLocalNote(uuid: string, now: number): Note {
  return {
    uuid,
    title: "",
    content: "",
    author: null,
    role: "owner",
    createdAt: now,
    updatedAt: now,
    deleted: false,
    dirty: false,
    remote: false,
  };
}

export function isBlank(n: Pick<Note, "content">): boolean {
  return n.content.trim() === "";
}

export function isReadOnly(n: Pick<Note, "role">): boolean {
  return n.role === "viewer";
}

/** Next clock value for a local change: now, but always after the last one. */
export function nextClock(n: Pick<Note, "updatedAt">, now: number): number {
  return Math.max(now, n.updatedAt + 1);
}

export function toPush(n: Note): PushNote {
  return { uuid: n.uuid, title: n.title, content: n.content, updatedAt: n.updatedAt, deleted: n.deleted };
}

/** Title = first non-empty line, without Markdown markers (like the desktop). */
export function deriveTitle(content: string): string {
  let line =
    content
      .split("\n")
      .map((l) => l.trim())
      .find((l) => l !== "") ?? "";
  line = line.replace(/^#+/, "").trimStart();
  for (const prefix of ["[] ", "[x] ", "[X] ", "- ", "> "]) {
    if (line.startsWith(prefix)) {
      line = line.slice(prefix.length);
      break;
    }
  }
  const cleaned = line.replace(/[*_`~]/g, "");
  return Array.from(cleaned).slice(0, 120).join("").trim();
}

/** Swipe order: by creation, then uuid. */
export function byCreation(a: Note, b: Note): number {
  return a.createdAt - b.createdAt || (a.uuid < b.uuid ? -1 : a.uuid > b.uuid ? 1 : 0);
}
