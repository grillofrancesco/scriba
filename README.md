# Scriba

Lightweight notes that sync across devices — an antinote-style scratchpad.

| Part | Path | Stack |
| --- | --- | --- |
| Desktop app (Linux first) | `apps/desktop` | Rust + [GPUI](https://gpui.rs), SQLite |
| Website (sync viewer) | `apps/web` | TanStack Start + React |
| Backend | `convex/` | [Convex](https://convex.dev) + [Better Auth](https://better-auth.com) (Google) |
| Mobile (later) | `apps/mobile` | Expo / React Native |

## Quick start

```bash
bun install

# 1. backend — first run asks you to log in and create/select a project
bunx convex dev

# 2. website on http://localhost:3001
bun run web:dev

# 3. desktop app
cd apps/desktop && cargo run --release
```

One-time setup (Google OAuth client, Convex env vars, desktop config) is in
[docs/setup.md](docs/setup.md).

## Docs

- [docs/dev.md](docs/dev.md) — **run the dev servers and the desktop app**
- [docs/setup.md](docs/setup.md) — configuration step by step
- [docs/architecture.md](docs/architecture.md) — data model, sync, auth flow
- [docs/desktop.md](docs/desktop.md) — desktop features, shortcuts, platform limitations & roadmap
