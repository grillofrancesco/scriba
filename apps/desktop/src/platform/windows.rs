//! Windows 10 / 11.

use crate::ipc::Command;
use gpui::{App, InteractiveElement, Window, WindowControlArea};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HWND, INVALID_HANDLE_VALUE, LPARAM,
    LRESULT, RECT, WPARAM,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, CallWindowProcW, DefWindowProcW, GWLP_WNDPROC, GetWindowRect, HTBOTTOM,
    HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsIconic,
    IsZoomed, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowLongPtrW, SetWindowPos, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WNDPROC,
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
    // This process was just started by the user (Start menu, Ctrl+Alt+N), so
    // Windows lets it come to the front; pass that right on to the running
    // instance, which would otherwise only flash in the taskbar.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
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

/// Win+Shift+N → [`Command::Toggle`] while the app runs. When it isn't
/// running, the Start-menu shortcut's Ctrl+Alt+N (see [`install_shortcut`])
/// starts it: Windows only allows Ctrl+Alt+key on shortcuts, and the user
/// doesn't want Scriba running from login.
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

/// Creates the Start-menu shortcut `Scriba` → `scriba.exe --toggle` with the
/// shortcut key Ctrl+Alt+N (Explorer handles the key, so it works while
/// Scriba isn't running). The installer makes the same shortcut; this is for
/// the portable zip.
pub fn install_shortcut() -> anyhow::Result<String> {
    let exe = std::env::current_exe()?;
    let programs = dirs::data_dir()
        .ok_or_else(|| anyhow::anyhow!("no %APPDATA%"))?
        .join(r"Microsoft\Windows\Start Menu\Programs");
    let lnk = programs.join("Scriba.lnk");
    // WScript.Shell is the simplest way to write a .lnk with a hotkey; paths
    // go in through the environment, not the script text.
    let script = "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:SCRIBA_LNK); \
                  $s.TargetPath = $env:SCRIBA_EXE; $s.Arguments = '--toggle'; \
                  $s.IconLocation = $env:SCRIBA_EXE + ',0'; $s.Hotkey = 'CTRL+ALT+N'; \
                  $s.Description = 'Open or close Scriba (Ctrl+Alt+N)'; $s.Save()";
    let st = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("SCRIBA_LNK", &lnk)
        .env("SCRIBA_EXE", &exe)
        .status()?;
    anyhow::ensure!(st.success(), "powershell exited with {st}");
    Ok(format!(
        "Created {}: Ctrl+Alt+N now opens or closes Scriba.",
        lnk.display()
    ))
}

// ----- window -------------------------------------------------------------------

/// Same as Linux (the user's choice): save and quit. Ctrl+Alt+N, the Start
/// menu or Win+Shift+N start it again.
pub fn reduce(_window: &mut Window, cx: &mut App) {
    cx.quit();
}

/// Hotkey / `scriba --toggle`: in front → quit; minimised or behind other
/// windows → restore and focus. A minimised window can still be the
/// "active" one (e.g. when the Start menu had focus), hence the IsIconic.
pub fn toggle(window: &mut Window, cx: &mut App) {
    let minimised = match hwnd_of(window) {
        Some(h) => unsafe { IsIconic(h) != 0 },
        None => false,
    };
    if window.is_window_active() && !minimised {
        reduce(window, cx);
    } else {
        window.activate_window();
    }
}

fn hwnd_of(window: &Window) -> Option<HWND> {
    // the trait method: gpui's own `window_handle()` returns its window id
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

// ----- frameless window -------------------------------------------------------

/// GPUI's original window procedure, which the subclass forwards to.
static GPUI_WNDPROC: AtomicIsize = AtomicIsize::new(0);

/// Removes the 1 px border Windows 10 draws around the window (in the
/// accent colour, black for many users), which made the rounded corners look
/// square. GPUI keeps an invisible resize frame on the left, right and
/// bottom, and DWM outlines it. Here the whole window becomes client area
/// (nothing for DWM to outline; GPUI already paints the rounded corners with
/// a transparent background), and the resize edges are re-created inside it.
/// Maximised windows are left to GPUI.
pub fn init_window(window: &mut Window) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    unsafe {
        let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, frameless_wndproc as *const () as isize);
        if old == 0 {
            log::warn!("frameless window: {}", std::io::Error::last_os_error());
            return;
        }
        GPUI_WNDPROC.store(old, Ordering::SeqCst);
        // recompute the client area with the new WM_NCCALCSIZE
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

unsafe extern "system" fn frameless_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let maximised = IsZoomed(hwnd) != 0;
        match msg {
            // client area = whole window rect
            WM_NCCALCSIZE if wparam != 0 && !maximised => return 0,
            WM_NCHITTEST if !maximised => {
                if let Some(hit) = resize_edge(hwnd, lparam) {
                    return hit as LRESULT;
                }
            }
            // GPUI would first hand the press to the app as a mouse down,
            // and the editor under the edge takes it (no resize): start the
            // native resize directly.
            WM_NCLBUTTONDOWN if is_resize_hit(wparam as u32) => {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            _ => {}
        }
        let gpui: WNDPROC = std::mem::transmute(GPUI_WNDPROC.load(Ordering::SeqCst));
        CallWindowProcW(gpui, hwnd, msg, wparam, lparam)
    }
}

fn is_resize_hit(hit: u32) -> bool {
    matches!(
        hit,
        HTLEFT | HTRIGHT | HTTOP | HTBOTTOM | HTTOPLEFT | HTTOPRIGHT | HTBOTTOMLEFT | HTBOTTOMRIGHT
    )
}

/// Resize hit-test for a band along the window's edges (wider at the
/// corners, which are rounded and transparent).
unsafe fn resize_edge(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
        return None;
    }
    // screen coordinates, signed 16-bit each (multi-monitor can be negative)
    let x = (lparam & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    let edge = 5 * scale / 96;
    let corner = 14 * scale / 96;

    let left = x < r.left + edge;
    let right = x >= r.right - edge;
    let top = y < r.top + edge;
    let bottom = y >= r.bottom - edge;
    let near_left = x < r.left + corner;
    let near_right = x >= r.right - corner;
    let near_top = y < r.top + corner;
    let near_bottom = y >= r.bottom - corner;

    Some(match () {
        _ if (top && near_left) || (left && near_top) => HTTOPLEFT,
        _ if (top && near_right) || (right && near_top) => HTTOPRIGHT,
        _ if (bottom && near_left) || (left && near_bottom) => HTBOTTOMLEFT,
        _ if (bottom && near_right) || (right && near_bottom) => HTBOTTOMRIGHT,
        _ if left => HTLEFT,
        _ if right => HTRIGHT,
        _ if top => HTTOP,
        _ if bottom => HTBOTTOM,
        _ => return None,
    })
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
