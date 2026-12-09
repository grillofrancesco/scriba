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

First launch or "Session expired": from the repo root start the website with
`bun run web:prod`, click **Sign in with Google** in the app, and once the browser
tab says you're signed in stop the website again.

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
