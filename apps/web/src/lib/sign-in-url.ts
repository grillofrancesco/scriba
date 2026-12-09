/** Local path to return to after signing in ("/" when missing or not a path). */
export function safeRedirect(value: unknown): string {
  return typeof value === "string" && value.startsWith("/") && !value.startsWith("//")
    ? value
    : "/";
}

/**
 * The hosted sign-in page on Convex (convex/signIn.ts). After Google it comes
 * back to /auth/callback with a one-time token, then to `redirect`.
 */
export function hostedSignInUrl(redirect: string): string {
  const back = new URL("/auth/callback", import.meta.env.VITE_SITE_URL);
  back.searchParams.set("redirect", redirect);
  const url = new URL("/sign-in", import.meta.env.VITE_CONVEX_SITE_URL);
  url.searchParams.set("redirect_to", back.toString());
  return url.toString();
}
