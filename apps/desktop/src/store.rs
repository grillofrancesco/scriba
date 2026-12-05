//! Local SQLite storage. The UI thread is the only writer.

use anyhow::{Context as _, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub uuid: String,
    pub title: String,
    pub content: String,
    pub author: Option<String>,
    /// "owner" | "editor" | "viewer"
    pub role: String,
    pub created_at: i64,
    /// Last-write-wins clock (ms since epoch).
    pub updated_at: i64,
    /// Tombstone waiting to be pushed.
    pub deleted: bool,
    /// Has local changes not yet acknowledged by the server.
    pub dirty: bool,
    /// The server knows this note.
    pub remote: bool,
}

impl Note {
    pub fn new_local(now: i64) -> Self {
        Self {
            uuid: uuid::Uuid::new_v4().to_string(),
            title: String::new(),
            content: String::new(),
            author: None,
            role: "owner".into(),
            created_at: now,
            updated_at: now,
            deleted: false,
            dirty: false,
            remote: false,
        }
    }

    pub fn is_blank(&self) -> bool {
        self.content.trim().is_empty()
    }

    pub fn read_only(&self) -> bool {
        self.role == "viewer"
    }
}

/// Title = first non-empty line, without Markdown markers.
pub fn derive_title(content: &str) -> String {
    let line = content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let line = line.trim_start_matches('#').trim_start();
    let line = line
        .strip_prefix("[] ")
        .or_else(|| line.strip_prefix("[x] "))
        .or_else(|| line.strip_prefix("[X] "))
        .or_else(|| line.strip_prefix("- "))
        .or_else(|| line.strip_prefix("> "))
        .unwrap_or(line);
    let cleaned: String = line
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '`' | '~'))
        .collect();
    cleaned
        .chars()
        .take(120)
        .collect::<String>()
        .trim()
        .to_string()
}

pub struct Store {
    conn: Connection,
}

const COLS: &str =
    "uuid, title, content, author, role, created_at, updated_at, deleted, dirty, remote";

fn row_to_note(r: &rusqlite::Row) -> rusqlite::Result<Note> {
    Ok(Note {
        uuid: r.get(0)?,
        title: r.get(1)?,
        content: r.get(2)?,
        author: r.get(3)?,
        role: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        deleted: r.get::<_, i64>(7)? != 0,
        dirty: r.get::<_, i64>(8)? != 0,
        remote: r.get::<_, i64>(9)? != 0,
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).context("create data dir")?;
        }
        let conn = Connection::open(path).context("open sqlite")?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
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
             CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        Ok(Self { conn })
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let s = Self { conn };
        s.conn.execute_batch(
            "CREATE TABLE notes(uuid TEXT PRIMARY KEY, title TEXT NOT NULL DEFAULT '', content TEXT NOT NULL DEFAULT '',
               author TEXT, role TEXT NOT NULL DEFAULT 'owner', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
               deleted INTEGER NOT NULL DEFAULT 0, dirty INTEGER NOT NULL DEFAULT 0, remote INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        Ok(s)
    }

    /// Visible notes, oldest first (that's the swipe order).
    pub fn visible_notes(&self) -> Result<Vec<Note>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLS} FROM notes WHERE deleted = 0 ORDER BY created_at, uuid"
        ))?;
        let rows = st.query_map([], row_to_note)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn all_notes(&self) -> Result<Vec<Note>> {
        let mut st = self.conn.prepare(&format!("SELECT {COLS} FROM notes"))?;
        let rows = st.query_map([], row_to_note)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn dirty_notes(&self) -> Result<Vec<Note>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {COLS} FROM notes WHERE dirty = 1"))?;
        let rows = st.query_map([], row_to_note)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get(&self, uuid: &str) -> Result<Option<Note>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLS} FROM notes WHERE uuid = ?1"),
                [uuid],
                row_to_note,
            )
            .optional()?)
    }

    pub fn upsert(&self, n: &Note) -> Result<()> {
        self.conn.execute(
            &format!(
                "INSERT INTO notes({COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                 ON CONFLICT(uuid) DO UPDATE SET title=excluded.title, content=excluded.content,
                   author=excluded.author, role=excluded.role, created_at=excluded.created_at,
                   updated_at=excluded.updated_at, deleted=excluded.deleted, dirty=excluded.dirty,
                   remote=excluded.remote"
            ),
            params![
                n.uuid,
                n.title,
                n.content,
                n.author,
                n.role,
                n.created_at,
                n.updated_at,
                n.deleted as i64,
                n.dirty as i64,
                n.remote as i64
            ],
        )?;
        Ok(())
    }

    pub fn delete_row(&self, uuid: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM notes WHERE uuid = ?1", [uuid])?;
        Ok(())
    }

    /// Server acknowledged the push of version `updated_at`.
    pub fn mark_pushed(&self, uuid: &str, updated_at: i64) -> Result<()> {
        if let Some(n) = self.get(uuid)? {
            if n.deleted && n.updated_at <= updated_at {
                return self.delete_row(uuid);
            }
            self.conn.execute(
                "UPDATE notes SET remote = 1, dirty = CASE WHEN updated_at <= ?2 THEN 0 ELSE dirty END WHERE uuid = ?1",
                params![uuid, updated_at],
            )?;
        }
        Ok(())
    }

    /// The server kept its own copy over version `updated_at`.
    pub fn mark_superseded(&self, uuid: &str, updated_at: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE notes SET remote = 1, dirty = CASE WHEN updated_at <= ?2 THEN 0 ELSE dirty END WHERE uuid = ?1",
            params![uuid, updated_at],
        )?;
        Ok(())
    }

    /// Throws away local version `updated_at` (refused by the server): the
    /// next merge then takes the server copy whatever its clock.
    pub fn discard_local(&self, uuid: &str, updated_at: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE notes SET dirty = 0, updated_at = 0 WHERE uuid = ?1 AND updated_at <= ?2",
            params![uuid, updated_at],
        )?;
        Ok(())
    }

    /// The notes now sync with a different Convex deployment: forget what
    /// the old one knew, so every live note is uploaded instead of being
    /// treated as "removed from the server" (and deleted) by the next merge.
    pub fn rebind_deployment(&self, url: &str) -> Result<()> {
        let prev = self.kv_get("deployment")?;
        if prev.as_deref() == Some(url) {
            return Ok(());
        }
        if prev.is_some()
            || self
                .conn
                .query_row("SELECT COUNT(*) FROM notes WHERE remote = 1", [], |r| {
                    r.get::<_, i64>(0)
                })?
                > 0
        {
            self.conn.execute_batch(
                "DELETE FROM notes WHERE deleted = 1;
                 UPDATE notes SET remote = 0, dirty = 1, role = 'owner' WHERE role != 'viewer';
                 DELETE FROM notes WHERE role = 'viewer';",
            )?;
        }
        self.kv_set("deployment", url)
    }

    pub fn clear_all(&self) -> Result<()> {
        self.conn
            .execute_batch("DELETE FROM notes; DELETE FROM kv;")?;
        Ok(())
    }

    pub fn kv_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn kv_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO kv(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(derive_title("\n\n# Hello **world**\nbody"), "Hello world");
        assert_eq!(derive_title("[] buy milk"), "buy milk");
        assert_eq!(derive_title(""), "");
    }

    #[test]
    fn roundtrip_and_ack() {
        let s = Store::in_memory().unwrap();
        let mut n = Note::new_local(10);
        n.content = "hi".into();
        n.dirty = true;
        s.upsert(&n).unwrap();
        assert_eq!(s.dirty_notes().unwrap().len(), 1);
        s.mark_pushed(&n.uuid, 10).unwrap();
        let got = s.get(&n.uuid).unwrap().unwrap();
        assert!(!got.dirty && got.remote);
        // a newer local edit stays dirty after an older ack
        n.updated_at = 20;
        n.dirty = true;
        s.upsert(&n).unwrap();
        s.mark_pushed(&n.uuid, 10).unwrap();
        assert!(s.get(&n.uuid).unwrap().unwrap().dirty);
        // acked tombstones are removed
        n.deleted = true;
        s.upsert(&n).unwrap();
        s.mark_pushed(&n.uuid, 20).unwrap();
        assert!(s.get(&n.uuid).unwrap().is_none());
    }

    #[test]
    fn rebind() {
        let s = Store::in_memory().unwrap();
        let mut n = Note::new_local(10);
        n.content = "hi".into();
        n.remote = true;
        s.upsert(&n).unwrap();
        s.rebind_deployment("a").unwrap();
        let got = s.get(&n.uuid).unwrap().unwrap();
        assert!(got.dirty && !got.remote);
        s.mark_pushed(&n.uuid, 10).unwrap();
        s.rebind_deployment("a").unwrap(); // same deployment: untouched
        assert!(!s.get(&n.uuid).unwrap().unwrap().dirty);
        s.rebind_deployment("b").unwrap();
        assert!(s.get(&n.uuid).unwrap().unwrap().dirty);
    }

    #[test]
    fn superseded_and_discarded() {
        let s = Store::in_memory().unwrap();
        let mut n = Note::new_local(10);
        n.content = "hi".into();
        n.dirty = true;
        n.deleted = true;
        s.upsert(&n).unwrap();
        // a lost tombstone is kept (hidden) until the merge decides
        s.mark_superseded(&n.uuid, 10).unwrap();
        let got = s.get(&n.uuid).unwrap().unwrap();
        assert!(!got.dirty && got.remote && got.deleted);
        // a newer local edit is not discarded by an older refusal
        n.deleted = false;
        n.dirty = true;
        n.updated_at = 30;
        s.upsert(&n).unwrap();
        s.discard_local(&n.uuid, 20).unwrap();
        assert!(s.get(&n.uuid).unwrap().unwrap().dirty);
        s.discard_local(&n.uuid, 30).unwrap();
        let got = s.get(&n.uuid).unwrap().unwrap();
        assert!(!got.dirty && got.updated_at == 0);
    }
}
