# Setup

## 1. Convex project

```bash
bun install
bunx convex dev          # log in, create the "scriba" project, keep it running
```

`convex dev` writes `.env.local` at the repo root (`CONVEX_DEPLOYMENT`, `CONVEX_URL`).
Add the variables the website needs to the same file (replace `<name>`):

```dotenv
VITE_CONVEX_URL=https://<name>.convex.cloud
VITE_CONVEX_SITE_URL=https://<name>.convex.site
VITE_SITE_URL=http://localhost:3010
```

## 2. Google OAuth client

In [Google Cloud Console → APIs & Services → Credentials](https://console.cloud.google.com/apis/credentials):

1. *Create credentials → OAuth client ID → Web application*
2. **Authorized redirect URIs**: one per deployment, on its `.convex.site`
   address (Better Auth runs there, for every client):
   - `https://agreeable-jay-280.eu-west-1.convex.site/api/auth/callback/google` (dev)
   - `https://ceaseless-guineapig-532.eu-west-1.convex.site/api/auth/callback/google` (prod)
3. (OAuth consent screen: "External", add yourself as a test user.)

## 3. Convex environment variables

```bash
bunx convex env set BETTER_AUTH_SECRET "$(openssl rand -base64 32)"
bunx convex env set WEB_ORIGINS http://localhost:3010   # websites allowed to receive a sign-in (comma-separated)
bunx convex env set GOOGLE_CLIENT_ID <client id>
bunx convex env set GOOGLE_CLIENT_SECRET <client secret>
```

## 4. Website

```bash
bun run web:dev      # http://localhost:3010
```

## 5. Desktop

Create `~/.config/scriba/config.json`:

```json
{
  "convex_url": "https://<name>.convex.cloud"
}
```

(`convex_site_url` defaults to the `.convex.site` twin of `convex_url`.)

```bash
cd apps/desktop
cargo run --release              # first launch shows "Sign in with Google"
```

Signing in opens the sign-in page served by Convex
(`https://<name>.convex.site/sign-in`) in the browser; the website doesn't
need to be running.

Without an account: `SCRIBA_OFFLINE=1 cargo run` keeps notes local only.

## 6. Production (desktop without `convex dev`)

The production deployment is `ceaseless-guineapig-532`. It has the same env
vars as dev (its own `BETTER_AUTH_SECRET`, `WEB_ORIGINS=http://localhost:3010`,
the same Google client with the prod redirect URI from step 2). Better Auth's
address is the deployment's own `CONVEX_SITE_URL`, so there is nothing else
to set.

```bash
bunx convex deploy                 # push functions/schema/crons to prod
```

The desktop points at prod in `~/.config/scriba/config.json`:

```json
{
  "convex_url": "https://ceaseless-guineapig-532.eu-west-1.convex.cloud"
}
```

Neither sync nor sign-in needs anything running locally. The website (to view
notes and open share links) runs against prod with

```bash
bun run web:prod     # reads .env.prod.local (VITE_* of the prod deployment)
```

When `convex_url` changes, the desktop re-uploads all its local notes to the
new deployment on the next sync (nothing is deleted locally).

### Files

| What | Where |
| --- | --- |
| Notes database | `~/.local/share/scriba/notes.sqlite3` |
| Session token | `~/.local/share/scriba/session.json` (mode 600) |
| Config | `~/.config/scriba/config.json` |
