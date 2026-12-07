//! Windows 10 / 11.

use crate::ipc::Command;
use gpui::{App, InteractiveElement, Window, WindowControlArea};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

// ----- single instance ------------------------------------------------------

/// One pipe per user, so two accounts on the same PC don't see each other.
fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    format!(r"\\.\pipe\scriba-{user}")
}

/// Creates one server instance of the pipe. `first` fails if another
/// process already owns the name (single instance).
fn create_pipe(first: bool) -> std::io::Result<File> {
    let name: Vec<u16> = pipe_name().encode_utf16().chain(Some(0)).collect();
    let mut open_mode = PIPE_ACCESS_INBOUND;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // Default security: only this user (and admins/SYSTEM) can write to it.
    let h = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            512,
            0,
            std::ptr::null(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    // Safety: `h` is a valid handle we own; File closes it on drop.
    Ok(unsafe { File::from_raw_handle(h) })
}

/// Sends one line to a running instance. Returns false if none is running.
pub fn ipc_send(msg: &[u8]) -> bool {
    for _ in 0..10 {
        match OpenOptions::new().write(true).open(pipe_name()) {
            Ok(mut f) => return f.write_all(msg).is_ok(),
            // the server is between two clients: retry shortly
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => return false,
        }
    }
    false
}

/// Becomes the primary instance: calls `on_line` for every line received,
/// on a background thread, until it returns false.
pub fn ipc_listen(mut on_line: impl FnMut(&str) -> bool + Send + 'static) -> std::io::Result<()> {
    let mut pipe = create_pipe(true)?;
    std::thread::Builder::new()
        .name("scriba-ipc".into())
        .spawn(move || {
            loop {
                let connected =
                    unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) } != 0
                        || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                if connected {
                    let mut line = String::new();
                    let _ = BufReader::new(&pipe).read_line(&mut line);
                    if !on_line(line.trim()) {
                        break;
                    }
                }
                // one instance per client: drop (close) this one, open the next
                pipe = match create_pipe(false) {
                    Ok(p) => p,
                    Err(e) => {
                        log::warn!("single-instance pipe closed: {e}");
                        break;
                    }
                };
            }
        })?;
    Ok(())
}

/// Named pipes disappear with the process.
pub fn ipc_cleanup() {}

// ----- global hotkey ----------------------------------------------------------

/// Win+Shift+N → [`Command::Toggle`], for as long as the app runs (reduce
/// only minimises on Windows, so it always runs).
pub fn register_hotkey(tx: async_channel::Sender<Command>) {
    let spawned = std::thread::Builder::new()
        .name("scriba-hotkey".into())
        .spawn(move || unsafe {
            // WM_HOTKEY is posted to this thread's queue (no window).
            if RegisterHotKey(
                std::ptr::null_mut(),
                1,
                MOD_WIN | MOD_SHIFT | MOD_NOREPEAT,
                u32::from(b'N'),
            ) == 0
            {
                log::warn!(
                    "Win+Shift+N is used by another program: global hotkey unavailable ({})",
                    std::io::Error::last_os_error()
                );
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY && tx.send_blocking(Command::Toggle).is_err() {
                    break;
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("global hotkey thread: {e}");
    }
}

/// The hotkey is registered by the app itself: nothing to install.
pub fn install_shortcut() -> anyhow::Result<String> {
    Ok("On Windows, Scriba registers Win+Shift+N itself while it runs: nothing to install.".into())
}

// ----- window -------------------------------------------------------------------

/// Minimise to the taskbar; the app keeps running (and syncing), so the
/// hotkey can bring it back.
pub fn reduce(window: &mut Window, _cx: &mut App) {
    window.minimize_window();
}

/// Hotkey / `scriba --toggle`: focused → minimise; minimised or behind other
/// windows → restore and focus.
pub fn toggle(window: &mut Window, cx: &mut App) {
    if window.is_window_active() {
        reduce(window, cx);
    } else {
        window.activate_window();
    }
}

/// Makes `el` drag the window. GPUI's `start_window_move()` does nothing on
/// Windows; a caption hit-test area lets Windows move it natively (also
/// gives Aero Snap and double-click to maximise).
///
/// `occlude()` is required: GPUI first dispatches a press on the caption to
/// the app as a normal mouse down, and only lets Windows start the move if
/// nobody handled it. Without it the editor under the header takes the
/// press (starting a text selection) and the window never moves. The header
/// behind is then no longer "hovered" here, so the caller tracks this
/// element's hover itself.
pub fn drag_window<E: InteractiveElement>(el: E) -> E {
    el.occlude().window_control_area(WindowControlArea::Drag)
}

// ----- paths & process ------------------------------------------------------------

/// Local (not roaming) AppData: the SQLite database shouldn't roam.
pub fn data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("scriba")
}

/// The exe is a GUI program (no console window). When started from a
/// terminal, attach to it so `--help` and errors are printed there.
pub fn attach_console() {
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
