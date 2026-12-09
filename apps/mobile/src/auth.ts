// Android sign-in, same flow as the desktop (see docs/architecture.md → Auth):
//
// 1. open <convex site>/sign-in?app_redirect=<return URL> in a browser tab
//    (Custom Tab); the return URL is scriba://auth in the app (development
//    or release build) and
//    exp://<LAN ip>:8081/--/auth in Expo Go
// 2. the page signs in with Google and redirects to <return URL>?token=…
// 3. trade the one-time token for a Better Auth session token, kept in
//    SecureStore (encrypted with the Android Keystore)
// 4. the session token buys short-lived Convex JWTs (convexJwt below)

import Constants, { ExecutionEnvironment } from "expo-constants";
import * as Linking from "expo-linking";
import * as SecureStore from "expo-secure-store";
import * as WebBrowser from "expo-web-browser";
import { CONVEX_SITE_URL } from "./config";

export type Session = {
  token: string;
  name: string;
  email: string;
  image: string | null;
};

/** The session token was refused: the user must sign in again. */
export class SessionExpired extends Error {
  constructor() {
    super("Session expired");
  }
}

const SESSION_KEY = "scriba.session";

export async function loadSession(): Promise<Session | null> {
  const raw = await SecureStore.getItemAsync(SESSION_KEY);
  if (!raw) return null;
  try {
    const s = JSON.parse(raw) as Partial<Session>;
    if (typeof s.token !== "string" || typeof s.email !== "string") return null;
    return { token: s.token, email: s.email, name: s.name ?? s.email, image: s.image ?? null };
  } catch {
    return null;
  }
}

export async function clearSession(): Promise<void> {
  await SecureStore.deleteItemAsync(SESSION_KEY);
}

/**
 * Full interactive sign-in. Resolves with the new session, or null when the
 * user closed the browser tab.
 */
export async function signIn(): Promise<Session | null> {
  // Development and release builds: the app's own scheme. (createURL would
  // mix in the dev server address there: scriba://192.168.x.x:8081auth.)
  // Expo Go can't receive links from the browser, but keeps its exp:// URL.
  const returnUrl =
    Constants.executionEnvironment === ExecutionEnvironment.StoreClient
      ? Linking.createURL("auth")
      : "scriba://auth";
  const url = `${CONVEX_SITE_URL}/sign-in?app_redirect=${encodeURIComponent(returnUrl)}`;

  // On Android openAuthSessionAsync races "app became active" (reported as
  // dismiss) against "link received": when the first wins, the link with the
  // token arrives just after. Listening ourselves keeps it either way.
  let received: string | null = null;
  const subscription = Linking.addEventListener("url", ({ url: incoming }) => {
    if (incoming.startsWith(returnUrl)) received = incoming;
  });
  let redirect: string | null;
  try {
    const result = await WebBrowser.openAuthSessionAsync(url, returnUrl);
    redirect = result.type === "success" ? result.url : received;
    if (!redirect) {
      await new Promise((resolve) => setTimeout(resolve, 1000));
      redirect = received;
    }
  } finally {
    subscription.remove();
  }
  if (!redirect) return null;

  const { queryParams } = Linking.parse(redirect);
  const token = queryParams?.token;
  if (typeof token !== "string" || !token) throw new Error("The sign-in page returned no token");
  return await exchange(token);
}

async function exchange(oneTimeToken: string): Promise<Session> {
  const res = await fetch(`${CONVEX_SITE_URL}/api/auth/one-time-token/verify`, {
    method: "POST",
    headers: { "Content-Type": "application/json", Origin: CONVEX_SITE_URL },
    body: JSON.stringify({ token: oneTimeToken }),
  });
  if (!res.ok) {
    const body = await res.text().catch(() => "");
    throw new Error(`Token exchange failed (${res.status}) ${body}`.trim());
  }
  const data = (await res.json()) as {
    session?: { token?: string };
    user?: { name?: string | null; email?: string; image?: string | null };
  };
  if (!data.session?.token || !data.user?.email) throw new Error("Unexpected sign-in response");
  const session: Session = {
    token: data.session.token,
    name: data.user.name || data.user.email,
    email: data.user.email,
    image: data.user.image ?? null,
  };
  await SecureStore.setItemAsync(SESSION_KEY, JSON.stringify(session));
  return session;
}

/** Trades the session token for a Convex JWT (valid ~15 minutes). */
export async function convexJwt(sessionToken: string): Promise<string> {
  const res = await fetch(`${CONVEX_SITE_URL}/api/auth/convex/token`, {
    headers: { Authorization: `Bearer ${sessionToken}` },
  });
  if (res.status === 401) throw new SessionExpired();
  if (!res.ok) throw new Error(`Token endpoint returned ${res.status}`);
  const data = (await res.json()) as { token?: string | null };
  if (!data.token) throw new SessionExpired();
  return data.token;
}
