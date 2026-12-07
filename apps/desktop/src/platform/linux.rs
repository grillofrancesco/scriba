//! Linux / GNOME (Wayland).

use crate::ipc::Command;
use gpui::{App, InteractiveElement, MouseButton, Window};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

// ----- single instance ------------------------------------------------------

fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join("scriba.sock")
}

/// Sends one line to a running instance. Returns false if none is running.
pub fn ipc_send(msg: &[u8]) -> bool {
    let Ok(mut s) = UnixStream::connect(socket_path()) else {
        return false;
    };
    let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
    s.write_all(msg).is_ok()
}

/// Becomes the primary instance: calls `on_line` for every line received,
/// on a background thread, until it returns false.
pub fn ipc_listen(mut on_line: impl FnMut(&str) -> bool + Send + 'static) -> std::io::Result<()> {
    let path = socket_path();
    // stale socket from a crash
    if path.exists() && UnixStream::connect(&path).is_err() {
        let _ = std::fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path)?;
    std::thread::Builder::new()
        .name("scriba-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                let _ = BufReader::new(stream).read_line(&mut line);
                if !on_line(line.trim()) {
                    break;
                }
            }
        })?;
    Ok(())
}

pub fn ipc_cleanup() {
    let _ = std::fs::remove_file(socket_path());
}

// ----- global hotkey ----------------------------------------------------------

/// GNOME doesn't let apps grab keys: the hotkey is a custom shortcut running
/// `scriba --toggle` (see [`install_shortcut`]).
pub fn register_hotkey(_tx: async_channel::Sender<Command>) {}

/// Registers Super+Shift+N → `scriba --toggle` as a GNOME custom shortcut.
pub fn install_shortcut() -> anyhow::Result<String> {
    use std::process::Command as P;
    let exe = std::env::current_exe()?;
    let base = "org.gnome.settings-daemon.plugins.media-keys";
    let path = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/scriba/";
    let out = P::new("gsettings")
        .args(["get", base, "custom-keybindings"])
        .output()?;
    let current = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let mut list: Vec<String> = current
        .trim_start_matches("@as ")
        .trim_matches(['[', ']'])
        .split(',')
        .map(|s| s.trim().trim_matches('\'').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if !list.iter().any(|p| p == path) {
        list.push(path.to_string());
    }
    let value = format!(
        "[{}]",
        list.iter()
            .map(|p| format!("'{p}'"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let schema = format!("{base}.custom-keybinding:{path}");
    let run = |args: &[&str]| -> anyhow::Result<()> {
        let st = P::new("gsettings").args(args).status()?;
        anyhow::ensure!(st.success(), "gsettings {:?} failed", args);
        Ok(())
    };
    run(&["set", base, "custom-keybindings", &value])?;
    run(&["set", &schema, "name", "Scriba"])?;
    run(&[
        "set",
        &schema,
        "command",
        &format!("{} --toggle", exe.display()),
    ])?;
    run(&["set", &schema, "binding", "<Super><Shift>n"])?;
    Ok("Super+Shift+N now toggles Scriba.".into())
}

// ----- window -------------------------------------------------------------------

/// GPUI on Linux exits when its last window closes, and GNOME doesn't let an
/// app raise its own minimised window without an activation token: reduce
/// quits, and `scriba --toggle` relaunches (notes live in SQLite).
pub fn reduce(_window: &mut Window, cx: &mut App) {
    cx.quit();
}

/// `scriba --toggle` while running: the window is open, so reduce it.
pub fn toggle(window: &mut Window, cx: &mut App) {
    reduce(window, cx);
}

/// Nothing to adjust on the native window.
pub fn init_window(_window: &mut Window) {}

/// Makes `el` drag the window.
pub fn drag_window<E: InteractiveElement>(el: E) -> E {
    el.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
}

// ----- paths & process ------------------------------------------------------------

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("scriba")
}

/// The binary is a normal console program: nothing to do.
pub fn attach_console() {}
