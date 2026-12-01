# Running Scriba

One-time setup is already done (Convex project `scriba`, Google OAuth, env vars,
`~/.config/scriba/config.json`). See [setup.md](setup.md) if you ever need to redo it.

All commands start from the repo root (`~/Documenti/personal-projects/scriba`).

## Run the app (production)

The backend is the Convex **prod** deployment (`ceaseless-guineapig-532`), always
online: there is no local backend to start.

### Desktop

```bash
cd apps/desktop
cargo build --release
./target/release/scriba
```

Notes sync with Convex directly; nothing else needs to run.

**Signing in** (first launch, or "Session expired"): start the website first
(below), then click **Sign in with Google** in the app. A browser tab opens, and
once it says "Scriba is signed in" you can stop the website again.

### Website — http://localhost:3001

```bash
bun run web:prod
```

Runs locally against prod (reads `.env.prod.local`). Use it to view notes, open
share links (`/join/<token>`) and sign in the desktop app.

### After changing code in `convex/`

```bash
bunx convex deploy
```

## Development (dev deployment)

Use the dev deployment (`agreeable-jay-280`) to try backend changes before
deploying them. Three terminals:

```bash
bunx convex dev        # 1. pushes every change in convex/ to dev; leave it open
bun run web:dev        # 2. website on http://localhost:3001, against dev
cd apps/desktop        # 3. desktop against dev
SCRIBA_CONVEX_URL=https://agreeable-jay-280.eu-west-1.convex.cloud cargo run
```

When the desktop switches deployment it re-uploads its local notes to the new
one, so dev and prod end up with the notes you had locally at the time.

Useful variants (in `apps/desktop`):

```bash
SCRIBA_OFFLINE=1 cargo run      # no sign-in, local notes only
SCRIBA_X11=1 cargo run          # via XWayland: bottom-right corner, always on top
RUST_LOG=info cargo run         # logging (sync, auth)
cargo test                      # editor / markdown / store unit tests
./target/release/scriba --install-shortcut   # once: Super+Shift+N → scriba --toggle
```

## Checking sync

1. Type in the desktop app.
2. The note appears on http://localhost:3001 within ~1 s; the header dot in the
   desktop app is green when connected, and the website shows a green "live" badge.

## Troubleshooting

| Problem | Fix |
| --- | --- |
| Google says "Access blocked" | Google Cloud Console → Google Auth Platform → Audience → add your Gmail as a test user |
| `redirect_uri_mismatch` | the redirect URI must be exactly `http://localhost:3001/api/auth/callback/google` |
| Desktop stuck on "Waiting for browser…" | the website isn't running |
| Desktop says "Session expired" | start the website and sign in again (signing out on the website also signs out the desktop) |
| Status line shows "Not synced (…)" | the server refused that note (e.g. too large); edit it to retry |
| Start from scratch locally | quit the app, delete `~/.local/share/scriba/` |
| `VITE_CONVEX_URL is not set` | check `.env.local` (dev) / `.env.prod.local` (prod) at the repo root contain the `VITE_*` lines |

## Data locations

| What | Where |
| --- | --- |
| Notes database | `~/.local/share/scriba/notes.sqlite3` |
| Desktop session | `~/.local/share/scriba/session.json` |
| Desktop config | `~/.config/scriba/config.json` (points to prod) |
| Web/Convex env | `.env.local` (dev), `.env.prod.local` (prod) — repo root, not committed |
| Convex dashboard (prod) | https://dashboard.convex.dev/d/ceaseless-guineapig-532 |
| Convex dashboard (dev) | https://dashboard.convex.dev/t/francesco-grillo/scriba-46dcd/agreeable-jay-280 |
