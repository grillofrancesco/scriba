# Desktop app

Rust + GPUI 0.2 (Zed's UI framework), SQLite (bundled), Convex Rust client.

```
apps/desktop/src
├── main.rs          CLI, single instance, window options
├── app.rs           root view: notes, header, overview, login, swipe, merge
├── editor/
│   ├── buffer.rs    text model: selection, undo/redo, line operations (tested)
│   ├── markdown.rs  live markdown per line, display↔source mapping (tested)
│   └── view.rs      GPUI element: layout, painting, input/IME, mouse, scroll
├── store.rs         SQLite
├── sync.rs          Convex engine (tokio)
├── auth.rs          loopback sign-in + JWT
├── ipc.rs           single instance: --toggle / --quit commands
├── platform/        everything OS-specific, one file per OS (table in mod.rs)
│   ├── linux.rs     unix socket, GNOME shortcut installer, reduce = quit
│   └── windows.rs   named pipe, hotkeys, frameless window, reduce = quit
├── config.rs
├── fonts.rs         fonts bundled from assets/fonts/ (Inter); add families here
└── theme.rs         light theme (colors, fonts, sizes)
```

`cargo test` runs the buffer / markdown / store tests.

## Features

- Light theme, dotted background, 3 px scrollbar.
- Live Markdown: formatting applies as soon as a span is closed; its syntax
  shows (dimmed) only while the caret touches it. Headings, `*bold*`,
  `_italic_`, ~~strike~~, `code`,
  links, bullet / ordered lists, `[]` / `[x]` tasks (click to toggle), quotes,
  fenced code blocks. Tables and images are out of scope.
- Header appears on hover: overview, sync status + position, new note, reduce.
  Drag the empty middle of the header to move the window.
- Overview: every note as a card; click to open, × to delete, + to create.
- Notes are ordered by creation; swiping past the last note creates a new
  one; leaving an empty note deletes it.

## Shortcuts

| Keys | Action |
| --- | --- |
| Super+Shift+N | open / reduce (global; GNOME: custom shortcut, Windows: built in) |
| Two-finger horizontal swipe, Ctrl+Alt+←/→, Ctrl+PgUp/PgDn | previous / next note |
| Ctrl+scroll down / up, Ctrl+O, header grid button | overview / back |
| Esc | close overview |
| Ctrl+N | new note |
| Ctrl+Shift+Backspace | delete note |
| Ctrl+Shift+↑/↓ | move line(s) up / down |
| Shift+Alt+↑/↓ | duplicate line(s) up / down |
| Ctrl+L | select line (repeat to extend) |
| Ctrl+Z / Ctrl+Shift+Z, Ctrl+Y | undo / redo |
| Ctrl+C / X / V | copy / cut / paste (no selection = whole line) |
| Ctrl+B / Ctrl+I | bold / italic |
| Ctrl+Enter | toggle task checkbox |
| Tab / Shift+Tab | indent / outdent (lists, selections) |
| Ctrl+←/→, Ctrl+Backspace/Delete | word movement / deletion |
| Ctrl+click | open link |
| Ctrl+Q | quit |

## "Reduce"

**Linux (GNOME):** GPUI on Linux exits when its last window closes, and GNOME
doesn't let an app raise its own minimised window without an activation
token. So *reduce* saves and exits, and `scriba --toggle` relaunches it
(startup is instant, notes live in SQLite; unsynced edits are pushed on next
launch). The global hotkey is a GNOME custom shortcut running
`scriba --toggle`, installed with `scriba --install-shortcut`.

**Windows:** same as Linux, *reduce* saves and exits (user's choice). The
hotkey is Ctrl+Alt+N, the shortcut key of the Start-menu shortcut
(`scriba --toggle`), so nothing runs at login; while Scriba runs it also
registers Win+Shift+N. See [windows.md](windows.md).

## Platform limitations & roadmap

| Feature | GNOME (Wayland) — now | Windows — now / other platforms |
| --- | --- | --- |
| Always on top | ❌ not available to Wayland clients on Mutter | KDE / Sway / Hyprland: `wlr-layer-shell` overlay surface. macOS: `NSPanel` floating level. Windows: `HWND_TOPMOST`. |
| Global hotkey | ✅ via GNOME custom shortcut → `scriba --toggle` | Windows: Start-menu shortcut key Ctrl+Alt+N → `scriba --toggle`; `RegisterHotKey` (Win+Shift+N) while running. XDG GlobalShortcuts portal (KDE, GNOME 48+); macOS `RegisterEventHotKey` |
| Pinch to overview | ❌ GPUI 0.2 doesn't receive Wayland pinch gestures → Ctrl+scroll / Ctrl+O / button | wire `zwp_pointer_gestures` (or upgrade GPUI when it lands); macOS magnify events |
| Hide instead of exit | ❌ (see "Reduce") | Windows: exits too (user's choice). macOS can hide the window |

## Later

- Dark theme; keyring storage for the session; resizing handles for the
  client-side-decorated window; search; share-link UI on desktop (the website
  already has it).
