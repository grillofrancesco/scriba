//! Linux / GNOME (Wayland).

use gpui::{InteractiveElement, MouseButton, Window};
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

// ----- window -------------------------------------------------------------------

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
