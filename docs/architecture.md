# Architecture

```
 ┌──────────────┐  websocket (convex crate)   ┌──────────────────────────┐
 │ desktop (Rust│ ──────────────────────────► │ Convex                    │
 │ GPUI+SQLite) │  JWT from Better Auth       │  notes / noteMembers /    │
 └──────┬───────┘                             │  users  +  betterAuth     │
        │ one-time login hand-off             │  component (sessions…)    │
        ▼                                     └────────────▲─────────────┘
 ┌──────────────┐  convex react client               │
 │ website      │ ───────────────────────────────────┘
 │ TanStack     │  /api/auth/* proxied to <deployment>.convex.site
 └──────────────┘
```

## Data model (`convex/schema.ts`)

| Table | Fields |
| --- | --- |
| `users` | `authId` (Better Auth user id), `email`, `name`, `image?` |
| `notes` | `uuid` (client-generated), `authorId`, `title`, `content`, `updatedAt` (LWW clock), `deletedAt?` (tombstone), `shareToken?`, `shareRole?` |
| `noteMembers` | `noteId`, `userId`, `role` (`owner` \| `editor` \| `viewer`) |

Better Auth's own tables (user, session, account, verification, jwks) live in
the `betterAuth` Convex component. `users.ensure` (called by every client after
sign-in) creates/refreshes the Scriba user from the Better Auth profile.

## Functions

| Function | Purpose |
| --- | --- |
| `users.ensure` / `users.me` | upsert / read the current user |
| `notes.list` | every note I'm a member of (tombstones included unless `includeDeleted: false`) |
| `notes.get` | one note + members (website) |
| `notes.upsert` | last-write-wins write: applied only if `updatedAt` is newer |
| `notes.createShareLink` / `revokeShareLink` | owner creates the invite token |
| `notes.joinWithShareLink` | adds the caller as a member (`/join/<token>` on the website) |

## Sync (desktop)

Offline-first; SQLite is the source of truth on the device.

- Every edit updates the note's `updated_at` (ms, monotonic per note) and sets
  `dirty`. Saves are debounced (350 ms) and queued to the sync engine.
- The sync engine (tokio thread) keeps a Convex subscription to `notes.list`
  and pushes `notes.upsert` sequentially. Acks clear `dirty` if no newer local
  edit happened meanwhile.
- On reconnect every dirty note is pushed again (idempotent thanks to LWW).
- Merging the server list (UI thread, single SQLite writer):
  - server newer **or same clock** → overwrite local (the open editor is updated
    in place); `notes.upsert` also keeps the server copy on ties
  - local newer → push again
  - tombstone newer → delete locally
  - a synced note that disappeared from the list (unshared) → delete locally
- Empty notes are never uploaded; leaving an empty note deletes it.
- `notes.upsert` returns `applied: false` when the server copy won: the client
  stops pushing that version and lets the merge take the server copy.
- `ConvexError` refusals are final: "Read-only" / "Not a member" discard the
  local change; others (e.g. "Note too large") keep it locally, shown in the
  status line, and are retried only after the next edit.
- `notes.list` returns `null` (not `[]`) when the caller isn't authenticated;
  the client restarts the session instead of treating it as "no notes".
- The handshake (`users:ensure` + first list) and each push time out after
  30 s and restart the session with backoff.
- Tombstones older than 30 days are hard-deleted by a daily cron
  (`notes.purgeTombstones`).
- The last synced deployment URL is kept in SQLite; when `convex_url` changes
  every live note is marked dirty/non-remote and re-uploaded.
- Deleting a shared note as a non-owner just leaves it (membership removed).

Clock skew between devices can make an older edit win; acceptable for v1,
a CRDT (Loro / yrs) can replace LWW later without changing the tables much.

## Auth

- Website: standard Better Auth + Convex setup (cookie session, Google).
- Desktop (`apps/desktop/src/auth.rs`):
  1. listens on `127.0.0.1:<random port>`
  2. opens `http://localhost:3001/desktop-auth?port=…&state=…`
  3. the page signs in with Google if needed, mints a Better Auth
     **one-time token** and redirects to the loopback callback
  4. the app exchanges it at `<site>/api/auth/one-time-token/verify` for a
     session token, stored in `~/.local/share/scriba/session.json` (0600)
  5. `GET <site>/api/auth/convex/token` with `Authorization: Bearer <session>`
     returns a 15-minute Convex JWT; the convex client re-fetches it on every
     reconnect and every 10 minutes.

  The desktop currently shares the browser's session: signing out on the
  website also signs out the desktop. Moving the token to the system keyring
  (Secret Service) is a TODO.
