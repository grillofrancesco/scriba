# Android app

Expo SDK 58 (React Native 0.88), in `apps/mobile`. It has its own
`node_modules` and `package-lock.json` (npm, not part of the bun workspace),
so Metro only sees the app's own packages.

```
apps/mobile
├── App.tsx          auth state, Convex provider, sign-in / signed-in screens
├── src/auth.ts      sign-in through the Convex page, SecureStore, Convex JWTs
├── src/api.ts       typed references to the functions in convex/ (types only)
├── src/config.ts    Convex deployment (prod by default)
└── app.json         name, package com.grillofrancesco.scriba, scheme scriba
```

Status: sign-in only. After signing in the app shows "Signed in" with your
name and whether Convex accepted the session. Notes and the editor come next
(see [android.md](android.md)).

## Sign-in

Same flow as the desktop ([architecture.md](architecture.md) → Auth):

1. The app opens `https://<deployment>.convex.site/sign-in?app_redirect=<return URL>`
   in a browser tab (Custom Tab).
2. The page signs in with Google, then shows "Signed in as …" with
   **Continue to the app** and **Use another account**. The tap is needed:
   Chrome silently blocks a page from opening an app by itself, without a tap.
   The button is a Chrome intent link
   (`intent://…#Intent;scheme=exp|scriba;package=…;end`, package
   `host.exp.exponent` for Expo Go); "Try this link" below it is the plain
   `<return URL>?token=<one-time token>`.
   The return URL is `scriba://auth` in the APK and
   `exp://<PC's LAN ip>:8081/--/auth` in Expo Go. The page accepts `exp://`
   only for private-network addresses (192.168.x, 10.x, 172.16–31.x).
3. The app trades the token for a session token, stored in SecureStore
   (encrypted with the Android Keystore), and fetches 15-minute Convex JWTs
   with it.

"Sign out" only forgets the session on the phone: the session is shared with
the phone's browser, so revoking it would sign that out too.

## Development: Expo Go on the phone

On Fedora, from the repo root:

```bash
cd apps/mobile
npm install            # first time, or after package.json changes
npx expo start         # prints a QR code
```

On the phone: install **Expo Go** from the Play Store, connect to the **same
Wi-Fi** as the PC, open Expo Go and scan the QR code. Saving a file reloads
the app.

- Uses **prod** by default. For dev:
  `EXPO_PUBLIC_CONVEX_URL=https://agreeable-jay-280.eu-west-1.convex.cloud npx expo start`
- Phone can't reach the PC (spinner, timeout): open the port in the firewall,
  `sudo firewall-cmd --add-port=8081/tcp` (add `--permanent` to keep it).
- Don't use `npx expo start --tunnel`: the return URL becomes a public
  `exp://…exp.direct` address, which the sign-in page refuses.
- Expo Go only includes Expo's own native modules. When we add
  `@expensify/react-native-live-markdown` (native code) the app will need a
  development build instead of Expo Go.

Checks before committing (in `apps/mobile`):

```bash
npx tsc --noEmit
npx expo-doctor
```

## Building the APK (Windows PC)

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
.\gradlew.bat assembleRelease
```

The first build takes a while (Gradle downloads its dependencies). Result:

```
apps\mobile\android\app\build\outputs\apk\release\app-release.apk
```

It is signed with the debug key that comes with the generated project: fine
for installing on your own phone, not for the Play Store. It talks to **prod**.

### Install on the phone

- Copy `app-release.apk` to the phone (USB, Google Drive, …), open it and
  allow installing from that source when asked; or
- with USB debugging on: `adb install -r app-release.apk`
  (`adb` is in `%LOCALAPPDATA%\Android\Sdk\platform-tools`).

To update, build again and install over the old one: notes and the session
are kept as long as the signing key doesn't change.

### Troubleshooting

| Problem | Fix |
| --- | --- |
| `Filename longer than 260 characters` / CMake path errors | clone to a short path such as `C:\src\scriba`; or enable long paths (`New-ItemProperty -Path "HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem" -Name LongPathsEnabled -Value 1 -PropertyType DWORD -Force`, admin) |
| `JAVA_HOME is not set` / wrong Java version | set `$env:JAVA_HOME` as above; `java -version` must say 17 |
| `SDK location not found` | set `$env:ANDROID_HOME`, or create `android\local.properties` with `sdk.dir=C:\\Users\\<you>\\AppData\\Local\\Android\\Sdk` |
| Licences not accepted | `& "$env:ANDROID_HOME\cmdline-tools\latest\bin\sdkmanager.bat" --licenses` (install *Android SDK Command-line Tools* in Android Studio first) |
| Sign-in page says "This sign-in link is not valid" | prod doesn't have the `app_redirect` support yet: `bunx convex deploy` from the Fedora PC |
| App doesn't come back after Google | the APK must be installed (not Expo Go) for `scriba://` to open it |
