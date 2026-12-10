# Android app

Expo SDK 58 (React Native 0.88), in `apps/mobile`. It has its own
`node_modules` and `package-lock.json` (npm, not part of the bun workspace),
so Metro only sees the app's own packages. Use `npm` / `npx` there, not bun.

```
apps/mobile
├── App.tsx                 auth state, Convex provider, sign-in screen
├── src/auth.ts             sign-in through the Convex page, SecureStore, Convex JWTs
├── src/api.ts              typed references to the functions in convex/ (types only)
├── src/config.ts           Convex deployment (prod by default)
├── src/notes/
│   ├── model.ts            Note type, titles, clocks (same rules as the desktop)
│   ├── store.ts            SQLite store (port of apps/desktop/src/store.rs)
│   ├── merge.ts            last-write-wins merge of notes:list (port of merge_remote)
│   ├── controller.ts       notes state, debounced saves, push queue, swipe/new/delete
│   ├── useNotes.ts         wires the controller to expo-sqlite, Convex and the app lifecycle
│   └── *.test.ts           unit tests (vitest, Node's built-in SQLite)
├── src/ui/NotesScreen.tsx  pager, header, overview
└── app.json                name, package com.grillofrancesco.scriba, scheme scriba
```

Status: sign-in, offline-first notes and sync. The editor is plain text for
now; live Markdown (`@expensify/react-native-live-markdown`) comes next (see
[android.md](android.md)).

## Notes

- **Swipe** left/right between notes (oldest first, like the desktop).
  Swiping past the last note starts a new one; leaving an empty note deletes it.
- **Header**: ▦ overview · sync dot and position · + new note · ⋯ menu
  (delete this note, sign out).
- **Overview**: every note as a card; tap to open, long-press to delete,
  + to create.
- Sync dot: green = connected and up to date, orange = connecting,
  grey = offline (edits are kept and pushed when back online).
- "Not synced (…)" under the header: the server refused the note (e.g. too
  large); it is kept on the phone and retried after the next edit.
- Read-only notes (shared with you as viewer) can't be edited.
- **Sign out** deletes the notes stored on the phone (they stay on the
  server); signing in with another account also starts from an empty phone.

Sync follows the desktop rules ([architecture.md](architecture.md) → Sync):
SQLite on the phone is the source of truth, every edit gets a newer clock and
is saved after 350 ms (and immediately when the app goes to the background),
pushes go one at a time with only the latest version of each note, the
`notes:list` subscription is merged with last-write-wins, a version that
lost to the server is never pushed again, and a `null` list is never taken
as "no notes".

There are two builds of the same app (same package, so one replaces the
other on the phone):

| Build | Gradle task | JavaScript | Use |
| --- | --- | --- | --- |
| **Development build** | `assembleDebug` | loaded live from `npx expo start` on the Fedora PC (QR code) | day-to-day development |
| **Release APK** | `assembleRelease` | bundled inside the APK | using the app; no PC needed |

Both are built on the Windows PC (see below). Rebuild the development build
only when native code changes (a new native module in `package.json`, or
`app.json` changes); JavaScript changes just reload.

**Expo Go doesn't work** for this app: it can't receive the link the sign-in
page sends back (Chrome finds no app for it and opens the Play Store).

## Sign-in

Same flow as the desktop ([architecture.md](architecture.md) → Auth):

1. The app opens `https://<deployment>.convex.site/sign-in?app_redirect=scriba://auth`
   in a browser tab (Custom Tab).
2. The page signs in with Google, then shows "Signed in as …" with
   **Continue to the app** and **Use another account**. The tap is needed:
   Chrome silently blocks a page from opening an app by itself, without a tap.
   The button is a Chrome intent link
   (`intent://auth?token=…#Intent;scheme=scriba;package=com.grillofrancesco.scriba;end`);
   "Try this link" below it is the plain `scriba://auth?token=<one-time token>`.
3. The app trades the token for a session token, stored in SecureStore
   (encrypted with the Android Keystore), and fetches 15-minute Convex JWTs
   with it.

The page also accepts `exp://<private-network ip>…` return addresses (Expo
Go); they are unused for now.

"Sign out" only forgets the session on the phone: the session is shared with
the phone's browser, so revoking it would sign that out too.

## Development

Once: build and install the **development build** (see "Building on the
Windows PC" below).

Then, on Fedora, from the repo root:

```bash
cd apps/mobile
npm install            # first time, or after package.json changes
npx expo start         # prints a QR code
```

On the phone (same **Wi-Fi** as the PC): open **Scriba** (the development
build); its launcher lists the dev server or offers **Scan QR code**. Pick
it, or scan the QR code with the phone's camera. Saving a file reloads the
app; shake the phone for the developer menu.

- Uses **prod** by default. For dev:
  `EXPO_PUBLIC_CONVEX_URL=https://agreeable-jay-280.eu-west-1.convex.cloud npx expo start`
- Phone can't reach the PC (spinner, timeout): open the port in the firewall,
  `sudo firewall-cmd --add-port=8081/tcp` (add `--permanent` to keep it).
  Or type the address by hand in the launcher: `http://<PC ip>:8081`.

Checks before committing (in `apps/mobile`):

```bash
npm run typecheck
npm test               # store, merge and controller tests
npx expo-doctor
```

## Building on the Windows PC

The APK contains native Android code (React Native, Expo modules) compiled
by Gradle, so the build needs a JDK and the Android SDK. They are on the
Windows PC (Android Studio); the Fedora machine doesn't have them.

### One-time setup

```powershell
winget install Microsoft.OpenJDK.17      # Expo SDK 58 wants JDK 17
winget install OpenJS.NodeJS.LTS
winget install Git.Git
```

In Android Studio → *Settings → Languages & Frameworks → Android SDK*:

- *SDK Platforms*: **Android 17 (API 37)**
- *SDK Tools*: **Android SDK Build-Tools**, **NDK (Side by side)**, **CMake**,
  **Android SDK Platform-Tools**

Clone the repo into a **short path** (React Native's native build hits the
260-character path limit otherwise):

```powershell
git clone https://github.com/grillofrancesco/scriba.git C:\src\scriba
```

### Build

Open a **new** PowerShell (so PATH includes Node and the JDK):

```powershell
cd C:\src\scriba
git pull
cd apps\mobile

$env:JAVA_HOME = (Get-ChildItem "C:\Program Files\Microsoft\jdk-17*" | Select-Object -First 1).FullName
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"

npm ci                                         # exact versions from package-lock.json
npx expo prebuild --platform android --clean   # generates apps\mobile\android (not in git)
cd android

.\gradlew.bat assembleDebug      # development build
.\gradlew.bat assembleRelease    # release APK
```

The first build takes a while (Gradle downloads its dependencies). Results:

```
apps\mobile\android\app\build\outputs\apk\debug\app-debug.apk        development build
apps\mobile\android\app\build\outputs\apk\release\app-release.apk    release APK
```

Both are signed with the debug key that comes with the generated project:
fine for installing on your own phone, not for the Play Store. The release
APK talks to **prod**.

### Install on the phone

- Copy the `.apk` to the phone (USB, Google Drive, …), open it and allow
  installing from that source when asked; or
- with USB debugging on: `adb install -r app-debug.apk`
  (`adb` is in `%LOCALAPPDATA%\Android\Sdk\platform-tools`).

Installing one build over the other (or a newer one over an older one) keeps
the notes and the session, as long as the signing key doesn't change.

### Troubleshooting

| Problem | Fix |
| --- | --- |
| `Filename longer than 260 characters` / CMake path errors | clone to a short path such as `C:\src\scriba`; or enable long paths (`New-ItemProperty -Path "HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem" -Name LongPathsEnabled -Value 1 -PropertyType DWORD -Force`, admin) |
| `ninja: error: mkdir(…): No such file or directory` in `buildCMake…` (even from a short path with long paths enabled) | the `ninja.exe` bundled with the SDK's CMake 3.22.1 (1.10.2) ignores long paths, and React Native's C++ object paths reach ~310 characters. Replace it with ninja ≥ 1.12 (e.g. the one in Visual Studio, `…\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja\ninja.exe`, or from [ninja-build releases](https://github.com/ninja-build/ninja/releases)): copy it over `%LOCALAPPDATA%\Android\Sdk\cmake\3.22.1\bin\ninja.exe` (keep the old one), delete `android\app\.cxx` and build again |
| `JAVA_HOME is not set` / wrong Java version | set `$env:JAVA_HOME` as above; `java -version` must say 17 |
| `SDK location not found` | set `$env:ANDROID_HOME`, or create `android\local.properties` with `sdk.dir=C:\\Users\\<you>\\AppData\\Local\\Android\\Sdk` |
| Licences not accepted | `& "$env:ANDROID_HOME\cmdline-tools\latest\bin\sdkmanager.bat" --licenses` (install *Android SDK Command-line Tools* in Android Studio first) |
| Sign-in page says "This sign-in link is not valid" | prod doesn't have the latest `convex/signIn.ts`: `bunx convex deploy` from the Fedora PC |
| "Continue to the app" opens the Play Store | the installed app isn't `com.grillofrancesco.scriba` (e.g. using Expo Go): install the development build or the release APK |
