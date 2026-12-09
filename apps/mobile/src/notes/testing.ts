/// <reference types="node" />
// Test helpers (not imported by the app): an in-memory SQLite from Node's
// built-in node:sqlite behind the same SqlDb interface as expo-sqlite.

import { DatabaseSync } from "node:sqlite";
import type { SqlDb, SqlValue } from "./db";
import type { Note, RemoteNote } from "./model";

export function memoryDb(): SqlDb {
  const db = new DatabaseSync(":memory:");
  return {
    exec: (sql) => db.exec(sql),
    run: (sql, params: SqlValue[] = []) => {
      db.prepare(sql).run(...params);
    },
    all: <T,>(sql: string, params: SqlValue[] = []) => db.prepare(sql).all(...params) as T[],
    first: <T,>(sql: string, params: SqlValue[] = []) => (db.prepare(sql).get(...params) as T | undefined) ?? null,
    transaction: (task) => {
      db.exec("BEGIN");
      try {
        task();
        db.exec("COMMIT");
      } catch (e) {
        db.exec("ROLLBACK");
        throw e;
      }
    },
  };
}

let counter = 0;
export function testUuid(): string {
  counter += 1;
  return `00000000-0000-4000-8000-${String(counter).padStart(12, "0")}`;
}

export function note(over: Partial<Note> = {}): Note {
  return {
    uuid: testUuid(),
    title: "",
    content: "",
    author: null,
    role: "owner",
    createdAt: 1,
    updatedAt: 1,
    deleted: false,
    dirty: false,
    remote: false,
    ...over,
  };
}

export function remote(over: Partial<RemoteNote> & { uuid: string }): RemoteNote {
  return {
    title: "",
    content: "",
    updatedAt: 1,
    deletedAt: null,
    role: "owner",
    authorName: null,
    createdAt: 1,
    ...over,
  };
}
