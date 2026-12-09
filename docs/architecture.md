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

 Sign-in for every client: <deployment>.convex.site/sign-in (convex/signIn.ts)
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

Better Auth runs on Convex; its `baseURL` is the deployment's own
`CONVEX_SITE_URL` (`https://<deployment>.eu-west-1.convex.site`), which is
also where Google redirects (`/api/auth/callback/google`). Every client signs
in on the hosted page `/sign-in` there (`convex/signIn.ts`):

1. Not signed in: the page shows "Continue with Google". It calls
   `/api/auth/sign-in/social` on the same origin, so Google comes back to the
   page with a session cookie on `convex.site`.
2. Signed in: the page mints a Better Auth **one-time token** (3 minutes,
   single use) and redirects to the client that asked:
   - desktop: `/sign-in?port=…&state=…` → `http://127.0.0.1:<port>/callback?token=…&state=…`
   - website: `/sign-in?redirect_to=…` → `<redirect_to>?token=…`; the
     origin must be listed in the `WEB_ORIGINS` env var (also Better Auth's
     `trustedOrigins`), anything else is refused.
   - Android: `/sign-in?app_redirect=…` → `<app_redirect>?token=…`; only
     `scriba://…` (APK) or `exp://<private-network ip>…` (Expo Go). Instead
     of redirecting, the page shows "Continue to the app" (Chrome opens an
     app only after a tap) and "Use another account".
3. The client trades the token at `/api/auth/one-time-token/verify` for the
   session.

- **Desktop** (`apps/desktop/src/auth.rs`): listens on `127.0.0.1:<random
  port>`, opens the page, exchanges the token directly with Convex and keeps
  the session token in `~/.local/share/scriba/session.json` (0600).
  `GET <site>/api/auth/convex/token` with `Authorization: Bearer <session>`
  returns a 15-minute Convex JWT; the convex client re-fetches it on every
  reconnect and every 10 minutes.
- **Android** (`apps/mobile/src/auth.ts`): opens the page in a Custom Tab,
  exchanges the token like the desktop, keeps the session in SecureStore.
  See [mobile.md](mobile.md).
- **Website**: `/sign-in` redirects to the hosted page; `/auth/callback`
  verifies the token through the `/api/auth/*` proxy, which sets the session
  cookie on the website's own origin, so server rendering sees it.

All clients get the same Better Auth session as the browser on `convex.site`:
signing out on the website also signs out the desktop. Moving the desktop
token to the system keyring (Secret Service) is a TODO.
