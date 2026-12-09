# Running Scriba

All commands run from `apps/desktop`. The app syncs with the Convex prod
deployment (set in `~/.config/scriba/config.json`, `%APPDATA%\scriba\config.json`
on Windows): there is no backend to start.

## Run

```bash
cargo run --release
```

Builds (if needed) and starts the app.

## Build

```bash
cargo build --release
```

The first build takes several minutes; later ones only recompile Scriba.

## Where the build is and how to run it

| OS | Binary | Run |
| --- | --- | --- |
| Linux | `target/release/scriba` | `./target/release/scriba` |
| Windows | `target\release\scriba.exe` | `.\target\release\scriba.exe` or double-click |

Installer and portable zip for Windows: see [windows.md](windows.md).

## Signing in

First launch or "Session expired": click **Sign in with Google** in the app.
The browser opens Scriba's sign-in page (served by Convex, nothing to start);
once the tab says you're signed in you can close it.

## Testing on dev

Use the dev deployment (`agreeable-jay-280`) to try changes before prod.
Commands from the repo root unless noted.

**Once:** in [Google Cloud Console → Credentials](https://console.cloud.google.com/apis/credentials),
open the OAuth client and add both **Authorized redirect URIs**:

- `https://agreeable-jay-280.eu-west-1.convex.site/api/auth/callback/google` (dev)
- `https://ceaseless-guineapig-532.eu-west-1.convex.site/api/auth/callback/google` (prod)

**Backend:** push `convex/` to dev (`WEB_ORIGINS=http://localhost:3010` is
already set there):

```bash
bunx convex dev          # leave it open: pushes every change in convex/ to dev
```

**Website on dev:**

```bash
bun run web:dev          # http://localhost:3010
```

Open http://localhost:3010: it sends you to the sign-in page on
`agreeable-jay-280.eu-west-1.convex.site`, then Google, then back to the
website, signed in.

**Desktop on dev** (in `apps/desktop`):

```bash
rm ~/.local/share/scriba/session.json      # forces a new sign-in
SCRIBA_CONVEX_URL=https://agreeable-jay-280.eu-west-1.convex.cloud cargo run --release
```

Click **Sign in with Google**; the browser opens the same Convex page and,
once the tab says "Scriba is signed in", the app syncs with dev. Switching
deployment re-uploads your local notes to it (nothing is deleted locally).

**Check:** type in the desktop app; the note appears on the website within
about a second.

## Switching to prod

Once everything works on dev:

```bash
bunx convex env set --prod WEB_ORIGINS http://localhost:3010
bunx convex deploy                      # this deploy is the switch
```

Then:

1. **Desktop:** start it normally (without `SCRIBA_CONVEX_URL`, it uses
   `~/.config/scriba/config.json`, which points to prod; the `web_url` line
   there can be removed). If it says "Session expired", sign in again. The
   switch back from dev re-uploads local notes to prod.
2. **Website:** `bun run web:prod`, open http://localhost:3010 and sign in
   again.
3. **Windows PC:** same as the desktop above; no website to run there any more.
4. **Optional cleanup:** `SITE_URL` is no longer read:
   `bunx convex env remove SITE_URL` and `bunx convex env remove --prod SITE_URL`.

If something is wrong after the deploy, `git revert` the auth commits and run
`bunx convex deploy` again: the old flow uses `SITE_URL`, so keep it until
prod has worked for a while.

## Variants

```bash
SCRIBA_OFFLINE=1 cargo run --release   # no sign-in, local notes only
RUST_LOG=info cargo run --release      # logging (sync, auth)
```

On Windows (PowerShell): `$env:SCRIBA_OFFLINE=1; cargo run --release`.

## Freeing disk space

Avoid plain `cargo run` / `cargo build`: they create a separate debug build
(`target/debug`, several GB).

```bash
cargo clean --profile dev   # delete target/debug only
cargo clean                 # delete everything (next build starts from scratch)
```
