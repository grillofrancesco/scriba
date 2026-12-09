// Hosted sign-in page, served at https://<deployment>.convex.site/sign-in.
//
// Every client signs in here (Better Auth runs on this same origin):
//
//   desktop  /sign-in?port=<loopback port>&state=<nonce>
//            → http://127.0.0.1:<port>/callback?token=<one-time token>&state=…
//   website  /sign-in?redirect_to=<url on an origin listed in WEB_ORIGINS>
//            → <redirect_to>?token=<one-time token>
//   Android  /sign-in?app_redirect=scriba://auth            (APK)
//            /sign-in?app_redirect=exp://<LAN ip>:8081/--/auth  (Expo Go)
//            → <app_redirect>?token=<one-time token>
//            exp:// is accepted only for private-network hosts, so a link
//            can't send the token to an Expo server on the internet.
//
// Not signed in: the page shows "Continue with Google"; Google comes back to
// this same URL with a session cookie on this origin. Signed in: it mints a
// one-time token (3 minutes, single use) and redirects to the client, which
// trades it for a session at /api/auth/one-time-token/verify. For the app the
// redirect is a "Continue to the app" link (Chrome needs a tap to open an
// app), next to "Use another account" (signs this browser out).

import { httpAction } from "./_generated/server";
import { createAuth, webOrigins } from "./auth";

type Target =
  | { kind: "desktop"; port: number; state: string }
  | { kind: "web"; url: URL }
  | { kind: "app"; url: URL };

/** 127.x, 10.x, 172.16–31.x, 192.168.x, localhost. */
function isPrivateHost(host: string): boolean {
  if (host === "localhost") return true;
  const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(host);
  if (!m) return false;
  const [a, b] = [Number(m[1]), Number(m[2])];
  return a === 127 || a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

function parseAppRedirect(value: string): URL | null {
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return null;
  }
  if (url.protocol === "scriba:") return url;
  if (url.protocol === "exp:" && isPrivateHost(url.hostname)) return url;
  return null;
}

function parseTarget(params: URLSearchParams): Target | null {
  const port = params.get("port");
  const state = params.get("state");
  const redirectTo = params.get("redirect_to");
  const appRedirect = params.get("app_redirect");

  const given = [port !== null || state !== null, redirectTo !== null, appRedirect !== null];
  if (given.filter(Boolean).length !== 1) return null;

  if (appRedirect !== null) {
    const url = parseAppRedirect(appRedirect);
    return url ? { kind: "app", url } : null;
  }

  if (port !== null || state !== null) {
    const p = Number(port);
    if (!/^\d+$/.test(port ?? "") || p < 1024 || p > 65535) return null;
    if (!state || !/^[A-Za-z0-9_-]{8,128}$/.test(state)) return null;
    return { kind: "desktop", port: p, state };
  }

  if (redirectTo !== null) {
    let url: URL;
    try {
      url = new URL(redirectTo);
    } catch {
      return null;
    }
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    if (!webOrigins().includes(url.origin)) return null;
    return { kind: "web", url };
  }

  return null;
}

// Android package that handles each app scheme.
const APP_PACKAGES: Record<string, string> = {
  "scriba:": "com.grillofrancesco.scriba",
  "exp:": "host.exp.exponent", // Expo Go
};

/**
 * Chrome on Android opens an app reliably only from an intent link:
 * scriba://auth?token=… → intent://auth?token=…#Intent;scheme=scriba;package=…;end
 */
function androidIntent(appUrl: string): string {
  const url = new URL(appUrl);
  const scheme = url.protocol.slice(0, -1);
  const rest = appUrl.slice(url.protocol.length).replace(/^\/\//, "");
  const pkg = APP_PACKAGES[url.protocol];
  return `intent://${rest}#Intent;scheme=${scheme};${pkg ? `package=${pkg};` : ""}end`;
}

function destination(target: Target, token: string): string {
  if (target.kind === "desktop") {
    const url = new URL(`http://127.0.0.1:${target.port}/callback`);
    url.searchParams.set("token", token);
    url.searchParams.set("state", target.state);
    return url.toString();
  }
  const url = new URL(target.url);
  url.searchParams.set("token", token);
  return url.toString();
}

export const signInPage = httpAction(async (ctx, req) => {
  const params = new URL(req.url).searchParams;
  const target = parseTarget(params);
  if (!target) {
    return page(
      400,
      `<h1>Sign in to Scriba</h1>
       <p class="error">This sign-in link is not valid. Start the sign-in again from Scriba.</p>`,
    );
  }

  const auth = createAuth(ctx);
  const session = await auth.api.getSession({ headers: req.headers });
  if (session) {
    const { token } = await auth.api.generateOneTimeToken({ headers: req.headers });
    const to = destination(target, token);
    if (target.kind !== "app") {
      return new Response(null, {
        status: 302,
        headers: { Location: to, "Cache-Control": "no-store" },
      });
    }
    // Chrome (and the Custom Tab the app opens) only opens another app
    // after a tap on the page: a plain redirect to scriba:// / exp:// is
    // silently blocked. So the app gets a "Continue" link to tap.
    const who = session.user.name
      ? `${escapeHtml(session.user.name)}<br><span class="muted">${escapeHtml(session.user.email)}</span>`
      : escapeHtml(session.user.email);
    return page(
      200,
      `<h1>Sign in to Scriba</h1>
       <p class="muted">Signed in as</p>
       <p>${who}</p>
       <a class="btn" href="${escapeHtml(androidIntent(to))}">Continue to the app</a>
       <p class="small muted">Didn't open? <a href="${escapeHtml(to)}">Try this link</a></p>
       <button id="switch" class="link">Use another account</button>
       <p id="error" class="error"></p>
       <script>
         const button = document.getElementById("switch");
         button.addEventListener("click", async () => {
           button.disabled = true;
           try {
             const res = await fetch("/api/auth/sign-out", {
               method: "POST",
               headers: { "Content-Type": "application/json" },
               body: "{}",
             });
             if (!res.ok) throw new Error("Sign-out failed (" + res.status + ")");
             location.reload();
           } catch (e) {
             document.getElementById("error").textContent = e instanceof Error ? e.message : String(e);
             button.disabled = false;
           }
         });
       </script>`,
    );
  }

  const subtitle =
    target.kind === "desktop"
      ? "Sign in to connect the desktop app to your account."
      : target.kind === "app"
        ? "Sign in to connect the Android app to your account."
        : "Your notes, synced across devices.";
  const error = params.get("error");
  return page(
    200,
    `<h1>Sign in to Scriba</h1>
     <p class="muted">${subtitle}</p>
     <button id="google" class="btn">Continue with Google</button>
     <p id="error" class="error">${error ? `Sign-in failed (${escapeHtml(error)}). Try again.` : ""}</p>
     <script>
       const button = document.getElementById("google");
       const errorEl = document.getElementById("error");
       button.addEventListener("click", async () => {
         button.disabled = true;
         button.textContent = "Redirecting…";
         errorEl.textContent = "";
         const back = new URL(location.href);
         back.searchParams.delete("error");
         try {
           const res = await fetch("/api/auth/sign-in/social", {
             method: "POST",
             headers: { "Content-Type": "application/json" },
             body: JSON.stringify({
               provider: "google",
               callbackURL: back.toString(),
               errorCallbackURL: back.toString(),
             }),
           });
           const data = await res.json().catch(() => null);
           if (!res.ok || !data || !data.url) {
             throw new Error((data && data.message) || "Sign-in failed (" + res.status + ")");
           }
           location.href = data.url;
         } catch (e) {
           errorEl.textContent = e instanceof Error ? e.message : String(e);
           button.disabled = false;
           button.textContent = "Continue with Google";
         }
       });
     </script>`,
  );
});

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

// Same look as the website (apps/web/src/styles/app.css).
function page(status: number, body: string): Response {
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Sign in · Scriba</title>
<style>
  :root {
    --bg: #f7f6f2; --paper: #ffffff; --ink: #26241f; --muted: #8a867c;
    --line: #e7e4dc; --dot: #d9d5cb; --error: #c4473a;
    font-family: ui-sans-serif, "Inter", system-ui, -apple-system, "Segoe UI", sans-serif;
    color: var(--ink); background: var(--bg);
  }
  * { box-sizing: border-box; }
  body {
    margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 24px;
    background-color: var(--bg);
    background-image: radial-gradient(var(--dot) 1px, transparent 1.2px);
    background-size: 18px 18px;
  }
  .brand { position: fixed; top: 14px; left: 28px; font-weight: 650; letter-spacing: -0.02em; font-size: 18px; }
  .card {
    width: min(380px, 100%); text-align: center;
    background: var(--paper); border: 1px solid var(--line); border-radius: 12px; padding: 18px 20px;
    box-shadow: 0 1px 2px rgba(40, 35, 20, 0.04), 0 6px 20px rgba(40, 35, 20, 0.04);
  }
  h1 { font-size: 20px; margin: 0 0 6px; letter-spacing: -0.02em; }
  p { margin: 6px 0; }
  .muted { color: var(--muted); }
  .error { color: var(--error); min-height: 1em; }
  .btn {
    margin-top: 14px; width: 100%; padding: 9px 14px; font: inherit; font-weight: 550;
    border-radius: 9px; border: 1px solid var(--ink); background: var(--ink); color: #fff; cursor: pointer;
  }
  .btn:disabled { opacity: 0.6; cursor: default; }
  a.btn { display: block; text-decoration: none; }
  .small { font-size: 13px; margin-top: 10px; }
  .small a { color: inherit; text-decoration: underline; }
  .link {
    margin-top: 10px; padding: 4px; font: inherit; font-size: 14px; color: var(--muted);
    background: none; border: none; text-decoration: underline; cursor: pointer;
  }
  .link:disabled { opacity: 0.6; cursor: default; }
</style>
</head>
<body>
<div class="brand">scriba</div>
<div class="card">
${body}
</div>
</body>
</html>`;
  return new Response(html, {
    status,
    headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" },
  });
}
