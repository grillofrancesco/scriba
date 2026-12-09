// Local SQLite storage, the source of truth on the phone. Port of
// apps/desktop/src/store.rs (same table, same rules).

import type { SqlDb } from "./db";
import { byCreation, type Note, type Role } from "./model";

type Row = {
  uuid: string;
  title: string;
  content: string;
  author: string | null;
  role: string;
  created_at: number;
  updated_at: number;
  deleted: number;
  dirty: number;
  remote: number;
};

const COLS = "uuid, title, content, author, role, created_at, updated_at, deleted, dirty, remote";

function toNote(r: Row): Note {
  return {
    uuid: r.uuid,
    title: r.title,
    content: r.content,
    author: r.author,
    role: (r.role === "editor" || r.role === "viewer" ? r.role : "owner") as Role,
    createdAt: r.created_at,
    updatedAt: r.updated_at,
    deleted: r.deleted !== 0,
    dirty: r.dirty !== 0,
    remote: r.remote !== 0,
  };
}

export class Store {
  constructor(private db: SqlDb) {
    db.exec(`
      PRAGMA journal_mode = WAL;
      CREATE TABLE IF NOT EXISTS notes(
        uuid TEXT PRIMARY KEY,
        title TEXT NOT NULL DEFAULT '',
        content TEXT NOT NULL DEFAULT '',
        author TEXT,
        role TEXT NOT NULL DEFAULT 'owner',
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0,
        dirty INTEGER NOT NULL DEFAULT 0,
        remote INTEGER NOT NULL DEFAULT 0
      );
      CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
    `);
  }

  transaction(task: () => void): void {
    this.db.transaction(task);
  }

  /** Visible notes, oldest first (that's the swipe order). */
  visibleNotes(): Note[] {
    return this.db
      .all<Row>(`SELECT ${COLS} FROM notes WHERE deleted = 0 ORDER BY created_at, uuid`)
      .map(toNote)
      .sort(byCreation);
  }

  allNotes(): Note[] {
    return this.db.all<Row>(`SELECT ${COLS} FROM notes`).map(toNote);
  }

  dirtyNotes(): Note[] {
    return this.db.all<Row>(`SELECT ${COLS} FROM notes WHERE dirty = 1`).map(toNote);
  }

  get(uuid: string): Note | null {
    const r = this.db.first<Row>(`SELECT ${COLS} FROM notes WHERE uuid = ?`, [uuid]);
    return r ? toNote(r) : null;
  }

  upsert(n: Note): void {
    this.db.run(
      `INSERT INTO notes(${COLS}) VALUES (?,?,?,?,?,?,?,?,?,?)
       ON CONFLICT(uuid) DO UPDATE SET title=excluded.title, content=excluded.content,
         author=excluded.author, role=excluded.role, created_at=excluded.created_at,
         updated_at=excluded.updated_at, deleted=excluded.deleted, dirty=excluded.dirty,
         remote=excluded.remote`,
      [
        n.uuid,
        n.title,
        n.content,
        n.author,
        n.role,
        n.createdAt,
        n.updatedAt,
        n.deleted ? 1 : 0,
        n.dirty ? 1 : 0,
        n.remote ? 1 : 0,
      ],
    );
  }

  deleteRow(uuid: string): void {
    this.db.run("DELETE FROM notes WHERE uuid = ?", [uuid]);
  }

  /** Server acknowledged the push of version `updatedAt`. */
  markPushed(uuid: string, updatedAt: number): void {
    const n = this.get(uuid);
    if (!n) return;
    if (n.deleted && n.updatedAt <= updatedAt) {
      this.deleteRow(uuid);
      return;
    }
    this.db.run(
      "UPDATE notes SET remote = 1, dirty = CASE WHEN updated_at <= ? THEN 0 ELSE dirty END WHERE uuid = ?",
      [updatedAt, uuid],
    );
  }

  /** The server kept its own copy over version `updatedAt`. */
  markSuperseded(uuid: string, updatedAt: number): void {
    this.db.run(
      "UPDATE notes SET remote = 1, dirty = CASE WHEN updated_at <= ? THEN 0 ELSE dirty END WHERE uuid = ?",
      [updatedAt, uuid],
    );
  }

  /**
   * Throws away local version `updatedAt` (refused by the server): the next
   * merge then takes the server copy whatever its clock.
   */
  discardLocal(uuid: string, updatedAt: number): void {
    this.db.run("UPDATE notes SET dirty = 0, updated_at = 0 WHERE uuid = ? AND updated_at <= ?", [
      uuid,
      updatedAt,
    ]);
  }

  /**
   * The notes now sync with a different Convex deployment: forget what the
   * old one knew, so every live note is uploaded instead of being treated as
   * "removed from the server" (and deleted) by the next merge.
   */
  rebindDeployment(url: string): void {
    const prev = this.kvGet("deployment");
    if (prev === url) return;
    const remoteCount = this.db.first<{ c: number }>("SELECT COUNT(*) AS c FROM notes WHERE remote = 1")?.c ?? 0;
    if (prev !== null || remoteCount > 0) {
      this.db.exec(`
        DELETE FROM notes WHERE deleted = 1;
        UPDATE notes SET remote = 0, dirty = 1, role = 'owner' WHERE role != 'viewer';
        DELETE FROM notes WHERE role = 'viewer';
      `);
    }
    this.kvSet("deployment", url);
  }

  clearAll(): void {
    this.db.exec("DELETE FROM notes; DELETE FROM kv;");
  }

  kvGet(key: string): string | null {
    return this.db.first<{ value: string }>("SELECT value FROM kv WHERE key = ?", [key])?.value ?? null;
  }

  kvSet(key: string, value: string): void {
    this.db.run(
      "INSERT INTO kv(key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
      [key, value],
    );
  }
}
