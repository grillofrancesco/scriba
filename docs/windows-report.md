# Windows build — final report

Branch `feat/windows`, built and tested on Windows 10 Home 22H2 (19045),
display at 100 %, Radeon RX 580. The final installer was built
on 7 December 2026.

## 1. Setup that was actually needed

| Step | Result |
| --- | --- |
| C++ build tools | Visual Studio Community 2026, *Desktop development with C++* workload. The installer must run **elevated**: `--passive` without admin rights exits with code 5007. |
| Windows SDK | 10.0.19041. It provides `fxc.exe` (GPUI shaders) and `rc.exe` (icon); both were found automatically, without `GPUI_FXC_PATH`. |
| Rust | rustup, stable 1.100.1 MSVC |
| NSIS | 3.13 |
| Bun | 1.4.5 (to run the website locally for sign-in) |
| CMake, NASM | **not needed** (aws-lc-sys built without them) |
| Config | `%APPDATA%\scriba\config.json` with the production `convex_url` and `web_url = http://localhost:3010` |

`windows.rs` and `build.rs` compiled **on the first try**: no compile fixes
were needed.

**Trap (agents only):** the Claude desktop app is an MSIX package.
Commands the agent runs write to `%APPDATA%` / `%LOCALAPPDATA%` and are
redirected into the package's private folder. As a result:

- the config, the session, the notes and a Start-menu shortcut were invisible
  to apps the user starts from Start ("Convex isn't configured", Scriba
  missing from Start);
- restarting Explorer from the agent's shell left Explorer inside the
  sandbox until a reboot.

`docs/windows.md` explains this. The fix was to let the user run the
installer, and to copy the files with a `.cmd` started through
`explorer.exe`.

## 2. Code changes

All Windows-specific code is in `src/platform/windows.rs`. Linux behaviour is
unchanged.

| Commit | Files | Change and reason |
| --- | --- | --- |
| e805270 | `platform/windows.rs`, `app.rs` | **Header drag moved nothing**: the editor under the caption area took the mouse press, so the native move never started. `drag_window` now adds `.occlude()`. `app.rs` adds a `drag_hover` flag so the header stays visible while the mouse is on the drag area: `occlude` hides the parent's hover. On Linux the drag area already started a move, and the extra flag only keeps the header shown. |
| 7dcbf09 | `packaging/windows/scriba.nsi` | The autostart label was cut off on the components page; shortened it. Superseded by the next commits. |
| f7416b9 | `platform/windows.rs`, `platform/linux.rs`, `main.rs`, `Cargo.toml` | **Rounded corners had a dark 1 px outline and square edges.** DWM outlines the invisible resize frame GPUI keeps, in the accent colour (dark here). New `init_window`: it subclasses the window procedure so the whole window is client area (`WM_NCCALCSIZE` → 0). It also re-creates the resize edges with `WM_NCHITTEST`, and sends resize presses to `DefWindowProcW`, because GPUI would otherwise hand them to the editor. Maximised windows are left to GPUI. On Linux, `init_window` is an empty function. **Reduce now quits** (user's choice). New dependencies: `raw-window-handle`, and the `Win32_UI_HiDpi` feature. |
| fbf0b6f | `scriba.nsi`, docs | No start at login (user's choice): the installer removes the `Run` entry made by older installers. Tried a Ctrl+Alt+N shortcut key on the Start-menu shortcut. |
| 5d65334 | `scriba.nsi`, `windows.rs`, docs | Dropped the Ctrl+Alt+N key: Explorer never picked it up on this PC, not even on a fresh test shortcut. |
| d942d00 | `windows.rs`, `mod.rs`, `main.rs` (help text), `Cargo.toml`, docs | **Dropped the Win+Shift+N hotkey** (user's choice). It existed only while Scriba ran, so it could close Scriba but never reopen it. `register_hotkey` is now empty on Windows; Linux keeps its GNOME shortcut. Scriba is opened from the Start menu only. |
| d3d2acf | `docs/windows.md` | Documented the MSIX AppData trap described in section 1. |

Other Windows fixes made along the way, now in `windows.rs`:

- `ipc_send` calls `AllowSetForegroundWindow`, so a second launch can bring
  the running window to the front instead of only flashing it in the
  taskbar.
- `toggle` checks `IsIconic`, because a minimised window can still count as
  the active one.

## 3. Checklists

**Build:** release build ✅ · `cargo test` 22/22 ✅ · clippy: only the 4 known
warnings ✅

**Window**

- ✅ Opens centred, no console window, no native title bar.
- ✅ Rounded corners **without** a dark outline. Checked on the real
  wallpaper with accent colour on window borders turned on.
- ✅ Icon in the taskbar and Alt+Tab.
- ✅ Header appears on hover and stays while the mouse is on its empty
  middle.
- ✅ Dragging the header moves the window.
- ✅ Header buttons respond.
- ✅ Resizing from the edges and corners works; the minimum size is
  respected.
- ⬜ Aero Snap to screen edges: not tested.
- ⬜ 125 % / 150 % scaling: not tested (100 % is crisp).

**Editor**

- ✅ Typing and live Markdown: bold, italic, headings, lists, tasks.
- ✅ Ctrl+C / Ctrl+V with Notepad.
- ✅ Ctrl+Z / Ctrl+Y.
- ✅ Ctrl+click on a `[text](url)` link opens the browser.
- ✅ Ctrl+O overview.
- ✅ Ctrl+Alt+← / →.
- ⬜ Dead keys and the Win+. emoji panel: not tested.
- ⬜ Touchpad swipe and Ctrl+scroll: not tested (no touchpad).
- ✅ Keys work right after the overview opens. Before, Esc and Ctrl+O did
  nothing until a click, because `show_overview` didn't focus the root view
  (shared code, Linux too). Fixed on `fix/editor-polish`, with your OK.

**Open / close / single instance**

- ✅ × saves and quits.
- ✅ Ctrl+Q quits.
- ✅ `--quit` closes the running app; with nothing running it just exits.
- ✅ A second launch opens no second window; the existing one comes to the
  front.
- ✅ `--toggle`: quits Scriba when it is in front, otherwise brings it to the
  front.
- ✅ `--help` prints in PowerShell.
- ✅ Notes survive a restart.
- ➖ Win+Shift+N: removed by design (see d942d00).

**Sync**

- ✅ Sign-in through the browser.
- ✅ Notes sync both ways with the website within seconds.
- ✅ Green dot when connected.
- ✅ Works after a reboot when opened from Start (after the AppData fix).
- ⬜ Firewall prompt during sign-in: not observed.

**Installer**

- ✅ Installs per user, without a UAC prompt, into
  `%LOCALAPPDATA%\Programs\Scriba`.
- ✅ "Scriba" in Start (when the user runs the installer, see section 1).
- ✅ Nothing starts at login.
- ✅ Installing over a running copy closes it first.
- ✅ Listed in Settings → Apps; uninstalling keeps the notes.
- ⬜ SmartScreen on a downloaded copy: not tested (the exe is unsigned, so a
  warning is expected).

Artifacts, in `apps\desktop\target\release\`:

- `Scriba-0.1.0-setup.exe`
- `Scriba-0.1.0-portable.zip`

## 4. Differences from the original plan, and open questions

- **Decisions taken with the user:**
  - Reduce quits instead of hiding.
  - Nothing starts at login.
  - No global hotkey on Windows.
  - Frameless window.
- **After this report:** every open/close shortcut was removed on all
  platforms: `--toggle`, `--install-shortcut` (the GNOME Super+Shift+N
  shortcut), `--minimized` and Ctrl+Q. Scriba now closes only with the ×.
  The `--toggle` and Ctrl+Q items above no longer apply.
- **Open:** the sign-in website runs only on `localhost:3010`, so every PC
  that signs in needs it running locally.
- `apps/web/src/routeTree.gen.ts` showed a line-ending-only change made by
  the website's dev server. It was not committed.
