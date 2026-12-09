# Scriba

Lightweight notes that sync across devices — an antinote-style scratchpad.

| Part | Path | Stack |
| --- | --- | --- |
| Desktop app (Linux, Windows) | `apps/desktop` | Rust + [GPUI](https://gpui.rs), SQLite |
| Website (sync viewer) | `apps/web` | TanStack Start + React |
| Backend | `convex/` | [Convex](https://convex.dev) + [Better Auth](https://better-auth.com) (Google) |
| Mobile (later) | `apps/mobile` | Expo / React Native |

## Quick start

The backend is the Convex prod deployment, always online.

```bash
bun install

# desktop app
cd apps/desktop && cargo build --release && ./target/release/scriba

# website on http://localhost:3010 (needed to sign in the desktop app)
bun run web:prod
```

One-time setup (Google OAuth client, Convex env vars, desktop config) is in
[docs/setup.md](docs/setup.md).

## Docs

- [docs/instructions.md](docs/instructions.md) — **build and run the desktop app**
- [docs/setup.md](docs/setup.md) — configuration step by step
- [docs/architecture.md](docs/architecture.md) — data model, sync, auth flow
- [docs/desktop.md](docs/desktop.md) — desktop features, shortcuts, platform limitations & roadmap
- [docs/windows.md](docs/windows.md) — build, test and package the desktop app on Windows
- [docs/android.md](docs/android.md) — Android app plan (Expo)
