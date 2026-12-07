# Windows build — instructions for the agent on the Windows PC

You are working on **Scriba**, a small notes app (Rust + GPUI) whose
Windows-specific code was written on a Linux (Fedora) machine and **has never
been compiled on Windows**. Your job, on this Windows PC: set up the
toolchain, build, fix Windows-only compile errors, test the app against the
checklist below, build the installer, and report back.

Read the whole file before starting. Ask the user before doing anything this
file doesn't cover.

## Rules

1. Work on the branch **`feat/windows`** (`git checkout feat/windows && git pull`).
   Never commit to `main`, never merge.
2. Platform-specific code lives **only** in `apps/desktop/src/platform/`:
   `windows.rs` (Windows), `linux.rs` (Linux), `mod.rs` (the table of what
   each one does). Fix Windows problems in `windows.rs`. Do not change
   `linux.rs`, and do not change shared code (`app.rs`, `main.rs`, …) in a
   way that changes Linux behaviour; if a fix seems to need that, stop and
   ask the user.
3. If something needs a different approach on Windows, write it as a
   Windows-specific branch in `platform/windows.rs` (or a
   `#[cfg(windows)]` block in `build.rs` / `Cargo.toml`
   `[target.'cfg(windows)'.…]`). Don't replace the Linux implementation with
   a "works on both" compromise.
4. Commit in small steps with clear messages; push the branch when done.
5. Finish with the report described at the end.

## What was implemented for Windows (to verify)

| Area | Windows behaviour | Where |
| --- | --- | --- |
| Single instance, `--toggle`, `--quit` | named pipe `\\.\pipe\scriba-<USERNAME>`; a second launch hands its command to the running app and exits | `platform/windows.rs` (`ipc_*`), `ipc.rs` |
| Global hotkey | **none** (user's choice): Scriba is opened only from the Start menu. Tried and dropped: a Ctrl+Alt+N shortcut key on the Start-menu shortcut (Explorer didn't pick it up) and Win+Shift+N registered while Scriba runs (it could close the app but never reopen it). | `platform/windows.rs` (`register_hotkey` is empty) |
| Reduce (× button) | **quits** (saves first), like on Linux; the Start menu opens it again | `platform/windows.rs` (`reduce`, `toggle`) |
| Frameless window | the whole window is client area, so Windows 10 draws no 1 px (accent-colour) border around the rounded corners; resize edges re-created in a subclassed window procedure | `platform/windows.rs` (`init_window`) |
| Quit (Ctrl+Q, `scriba --quit`) | saves and exits | `app.rs` (`quit`) |
| Moving the window | the empty middle of the header (and the top strip of the login screen) is a caption area: drag to move, Aero Snap works | `platform/windows.rs` (`drag_window`) |
| No console window | `#![cfg_attr(windows, windows_subsystem = "windows")]`; when started from a terminal with arguments it attaches to it, so `--help` prints | `main.rs`, `platform::attach_console` |
| Data folder | `%LOCALAPPDATA%\scriba\` (notes.sqlite3, session.json) | `platform::data_dir` |
| Config | `%APPDATA%\scriba\config.json` | `config.rs` (unchanged) |
| Icon | placeholder `assets/icon/scriba.ico` embedded in the exe (resource id 1, also used by GPUI for the window/taskbar) | `build.rs`, `assets/windows/scriba.rc` |
| Start at login | **no** (user's choice); the installer removes the `Run` entry older versions made | `packaging/windows/scriba.nsi` |
| Installer | NSIS, per-user in `%LOCALAPPDATA%\Programs\Scriba`, Start-menu entry, uninstaller in Settings → Apps | `packaging/windows/scriba.nsi` |

Windows-only crates: `windows-sys` (dependency) and `embed-resource` (build
dependency), both under `[target.'cfg(windows)'…]` in `Cargo.toml`.

## 1. One-time setup

Run in PowerShell. `winget` ships with Windows 10/11.

```powershell
# C/C++ compiler, linker, Windows SDK (also provides rc.exe and fxc.exe)
winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"

# Rust (default toolchain: stable-x86_64-pc-windows-msvc)
winget install Rustlang.Rustup

winget install Git.Git
winget install NSIS.NSIS
```

Open a **new** terminal afterwards (so PATH is updated) and check:

```powershell
rustc -V; cargo -V; git --version
& "${env:ProgramFiles(x86)}\NSIS\makensis.exe" /VERSION
```

Only if the build asks for them (the `aws-lc-sys` crate, used for TLS, may):

```powershell
winget install Kitware.CMake
winget install NASM.NASM     # then add C:\Program Files\NASM to PATH
```

Then get the code:

```powershell
git clone https://github.com/grillofrancesco/scriba.git   # private repo: sign in to GitHub (or `git pull` in an existing clone)
cd scriba
git checkout feat/windows
```

## 2. Configure the app

The app needs the backend URL. Create `%APPDATA%\scriba\config.json`, with
the **same content as `~/.config/scriba/config.json` on the Linux PC** (ask
the user for the `convex_url` value):

```json
{
  "convex_url": "https://<deployment>.convex.cloud",
  "web_url": "http://localhost:3010"
}
```

Sign-in opens the website in the browser, and the website currently runs
only locally (`http://localhost:3010`, which is also the Google OAuth
redirect). So to test sign-in and sync, run the website on this PC too:

```powershell
winget install Oven-sh.Bun
# from the repo root; .env.prod.local is not in git: ask the user to copy it
# from the Linux PC to the repo root first
bun install
bun run web:prod          # leave it running, http://localhost:3010
```

To test everything else without signing in, set `SCRIBA_OFFLINE=1`
(`$env:SCRIBA_OFFLINE=1` in PowerShell before starting the app).

## 3. Build

```powershell
cd apps\desktop
cargo build --release
cargo test
cargo clippy --all-targets
```

- Output: `apps\desktop\target\release\scriba.exe`.
- The first build takes several minutes (GPUI, SQLite and aws-lc compile C/C++
  code; GPUI's release build compiles its DirectX shaders with `fxc.exe` from
  the Windows SDK — if it can't find it, set `GPUI_FXC_PATH` to its full path,
  e.g. `C:\Program Files (x86)\Windows Kits\10\bin\<version>\x64\fxc.exe`).
- **Expect some compile errors in `src/platform/windows.rs`**: it was written
  against `windows-sys 0.61` without a compiler. Fix them there (types,
  imports, feature flags in `Cargo.toml`). Same for `build.rs`.
- `cargo test` must pass (22 tests). Clippy has 4 known warnings in
  `markdown.rs` / `sync.rs`; don't add new ones.

## 4. Test checklist

Run `target\release\scriba.exe` (double-click, or from PowerShell). Tick each
item, and note anything that fails or looks wrong (screenshots welcome).

**Window**
- [ ] Opens centered, no console window, rounded corners with no dark outline
      (also with "accent colour on title bars and window borders" on), no
      native title bar.
- [ ] Icon (placeholder "S") shows in the taskbar and Alt+Tab.
- [ ] Hovering the top of the window shows the header; it stays visible
      while the mouse is on its empty middle part.
- [ ] Dragging the empty middle of the header moves the window; dragging to
      a screen edge snaps it.
- [ ] The header buttons (overview, +, ×) still respond to clicks.
- [ ] Resizing from the edges works; minimum size is respected.
- [ ] Text is crisp at 100 % and at 125 %/150 % display scaling.

**Editor** (spot check, see docs/desktop.md for the full list)
- [ ] Typing, live Markdown (`*bold*`, `_italic_`, headings, lists, `[]` tasks).
- [ ] Ctrl+C / Ctrl+V with other apps, Ctrl+Z / Ctrl+Y.
- [ ] Accented characters / dead keys and Win+. (emoji panel) insert correctly.
- [ ] Ctrl+click on a link opens the browser.
- [ ] Ctrl+O / Ctrl+scroll: overview; touchpad two-finger horizontal swipe
      and Ctrl+Alt+←/→: previous / next note.

**Reduce / hotkey / single instance**
- [ ] × button → saves and quits.
- [ ] Win+Shift+N does nothing (no global shortcut on Windows).
- [ ] Launching `scriba.exe` again while it runs → no second window; the
      existing one comes to the front.
- [ ] `scriba.exe --toggle` from a terminal: quits Scriba when it is in
      front, otherwise brings it to the front.
- [ ] `scriba.exe --quit` closes the running app; with nothing running it
      just exits.
- [ ] Ctrl+Q quits.
- [ ] `scriba.exe --help` in PowerShell prints the help text.
- [ ] Notes survive quit + restart; they are in `%LOCALAPPDATA%\scriba\notes.sqlite3`.

**Sync** (needs config.json from step 2)
- [ ] First start shows the sign-in screen; "Sign in" opens the browser;
      after signing in the app shows the notes.
- [ ] A note typed on Windows appears on the website / Linux app within a few
      seconds, and vice versa. The header dot is green when connected.
- [ ] Windows Firewall shows **no** prompt during sign-in (the app only
      listens on 127.0.0.1).

## 5. Package

From `apps\desktop`, after `cargo build --release`:

```powershell
# version from Cargo.toml
$v = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

# installer → target\release\Scriba-<version>-setup.exe
& "${env:ProgramFiles(x86)}\NSIS\makensis.exe" /DVERSION=$v packaging\windows\scriba.nsi

# portable zip → target\release\Scriba-<version>-portable.zip
Compress-Archive -Force -Path target\release\scriba.exe -DestinationPath "target\release\Scriba-$v-portable.zip"
```

Installer checklist:
- [ ] Installs **without** an admin (UAC) prompt, into
      `%LOCALAPPDATA%\Programs\Scriba`.
- [ ] Start menu has "Scriba"; it launches the app.
- [ ] Nothing starts at login.
- [ ] Installing over a running copy closes it first and succeeds.
- [ ] Settings → Apps lists Scriba with its icon and version; uninstalling
      removes the program and the Start-menu entry, and **keeps**
      the notes in `%LOCALAPPDATA%\scriba`.
- [ ] Windows SmartScreen warns that the publisher is unknown (expected: the
      exe isn't signed) → "More info" → "Run anyway" works.

## 6. Report back

When done, commit and push `feat/windows`, then write a short report for the
user containing:

1. The setup steps that were actually needed (e.g. whether CMake/NASM were).
2. Every code change you made, file by file, and why (compile errors, bugs).
3. The checklists above with ✅ / ❌ and notes for each ❌.
4. Anything that behaved differently from this document, and open questions.

Do not try to work around a failing item by changing the design (e.g. a
different hotkey, a tray icon, different reduce behaviour): report it, the
user decides.

## Data locations on Windows

| What | Where |
| --- | --- |
| Program (installer) | `%LOCALAPPDATA%\Programs\Scriba\scriba.exe` |
| Notes database | `%LOCALAPPDATA%\scriba\notes.sqlite3` |
| Desktop session | `%LOCALAPPDATA%\scriba\session.json` |
| Desktop config | `%APPDATA%\scriba\config.json` |
| Start-menu shortcut | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Scriba.lnk` |

To start from scratch: quit the app, delete `%LOCALAPPDATA%\scriba\`.

**Agents running inside the Claude desktop app:** it is an MSIX package, so
files your shell writes under `%APPDATA%` / `%LOCALAPPDATA%` (config.json,
session, notes, even the installed exe and Start-menu shortcut) are
redirected to `%LOCALAPPDATA%\Packages\Claude_…\LocalCache\` and are
invisible to apps the user starts from Start ("Convex isn't configured",
shortcut missing from Start). Let the user run the installer and write
`config.json` themselves, or write those files from a `.cmd` opened with
`explorer.exe file.cmd` (it runs outside the package).
