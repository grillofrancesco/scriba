# Android app — plan

Status: steps 1–5 written (auth on `convex.site`, scaffold, sign-in, local
store + sync, notes UI with a plain-text editor); to be verified on the phone
with the development build. Live Markdown is next. Running and building the
app: [mobile.md](mobile.md).

## Decisions

| Topic | Decision |
| --- | --- |
| Where to work | Code on the Fedora machine; on the phone a **development build** (built once on Windows) loads the code from `npx expo start` (QR code). Expo Go can't receive the sign-in link. No Android SDK or emulator on Fedora. |
| APK build | On the Windows PC (Android Studio's SDK + JDK 17): `expo prebuild` + `gradlew assembleDebug` (development build) / `assembleRelease` (release APK), signed with the debug key. |
| Stack | Expo SDK 58 / React Native in `apps/mobile`, with its own npm `node_modules` (not in the bun workspace), `expo-dev-client` for the development build. |
| Distribution | A personal APK, installed by hand on my phone. No Play Store for now. |
| Test devices | The phone (development build, then the release APK); the emulator on the Windows PC. |
| Deployment | Prod by default (`EXPO_PUBLIC_CONVEX_URL` switches to dev). |
| Backend | Unchanged `convex/` functions and tables (`notes.list`, `notes.upsert`, `users.ensure`). Only the auth config changes (see Sign-in). |
| Auth host | Better Auth's `baseURL` moves from the website (`localhost:3010`) to `https://<deployment>.convex.site`, for **every** client. No client needs the website to sign in. |
| Sign-in on Android | The same Convex sign-in page as the desktop, returning to the app with a one-time token: `scriba://auth` (APK) or `exp://<LAN ip>:8081/--/auth` (Expo Go). |
| Editor | Live Markdown with `@expensify/react-native-live-markdown`, **after** sign-in and sync work. Until then a plain `TextInput`. |
| Scope v1 | Notes only: create, edit, delete, sync. |

## Priorities

Infrastructure and sync come first. The Markdown editor and polish come
only once sign-in and sync are reliable on both the emulator and the phone.

## Steps

1. **This plan** (`docs/android.md`), agreed before any code.
2. **Auth on `convex.site`** (own branch, before any Android code), tested on
   dev with the desktop and the website:
   - Convex: `baseURL` = the deployment's `convex.site` (`CONVEX_SITE_URL`); Google
     redirect URI `https://<deployment>.convex.site/api/auth/callback/google`
     (dev and prod).
   - Desktop: the browser hand-off page moves from the website
     (`/desktop-auth`) to a Convex HTTP route; it still mints a one-time
     token and redirects to the `127.0.0.1:<port>` loopback.
   - Website: Better Auth's `crossDomain` plugin; it becomes a notes viewer
     that is no longer needed for signing in.
   - Everyone signs in once more after the switch.
3. **Scaffold** on branch `feat/android`: Expo app in `apps/mobile`, added
   to the bun workspaces; the development build runs on the emulator and on the
   phone (USB / Wi-Fi).
4. **Sign-in** against the Convex **dev** deployment: Google → Better Auth
   → back into the app, session stored on the device, Convex client
   authenticated, `users.ensure` called.
5. **Local store + sync engine**: expo-sqlite as the source of truth on the
   device; port the rules in [architecture.md](architecture.md) → "Sync
   (desktop)" to TypeScript (LWW on `updatedAt`, `dirty` flag, debounced
   saves, sequential `notes.upsert`, tombstones, `applied: false`,
   `ConvexError` handling, `null` list = session restart, timeouts with
   backoff, empty notes never uploaded, re-upload when the deployment URL changes).
   Verify desktop + website + phone live together on dev.
6. **Editor and UI**: swipe between notes, overview grid, new / delete,
   sync dot; then live Markdown with `@expensify/react-native-live-markdown`,
   with the same syntax as the desktop (`*bold*`, `_italic_`, `[]` / `[x]`
   tasks, …).
7. **APK build** (`eas build --local` on Fedora, or EAS in the cloud) and
   install on the phone, pointed at **prod**.

## Later

- **Sharing**: open `/join/<token>` links in the app and show shared notes'
  members (the website already has it).
- Play Store distribution (signing, package listing).
- Dark theme.
