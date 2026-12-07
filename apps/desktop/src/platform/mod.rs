//! Everything that differs between operating systems, one file per OS.
//!
//! Each file exposes the same functions; the rest of the app calls them
//! through `crate::platform::*` and never uses `#[cfg]` itself.
//!
//! | Function | Linux (GNOME) | Windows |
//! | --- | --- | --- |
//! | `ipc_send` / `ipc_listen` / `ipc_cleanup` | unix socket in `$XDG_RUNTIME_DIR` | named pipe `\\.\pipe\scriba-<user>` |
//! | `register_hotkey` | nothing (GNOME custom shortcut runs `scriba --toggle`) | `RegisterHotKey(Win+Shift+N)` while running |
//! | `install_shortcut` | writes the GNOME custom shortcut with `gsettings` | Start-menu shortcut `--toggle` with key Ctrl+Alt+N |
//! | `reduce` | quit (GNOME can't re-raise a minimised window) | quit (user's choice) |
//! | `toggle` | quit | quit if in front, else restore and focus |
//! | `init_window` | nothing | frameless: no 1 px DWM border, own resize edges |
//! | `drag_window` | `start_window_move()` on mouse down | caption hit-test area |
//! | `data_dir` | `~/.local/share/scriba` | `%LOCALAPPDATA%\scriba` |
//! | `attach_console` | nothing | attach to the parent console (GUI exe) |

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
compile_error!(
    "unsupported OS: add src/platform/<os>.rs with the functions listed in platform/mod.rs"
);
