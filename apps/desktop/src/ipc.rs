//! Single instance + toggle. `scriba --toggle` (bound to Super+Shift+N in
//! GNOME) tells a running instance to reduce itself; with no instance
//! running, it just starts the app.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Show,
    Quit,
}

fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join("scriba.sock")
}

/// Sends `cmd` to a running instance. Returns false if none is running.
pub fn send(cmd: Command) -> bool {
    let Ok(mut s) = UnixStream::connect(socket_path()) else {
        return false;
    };
    let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
    let msg = match cmd {
        Command::Toggle => "toggle\n",
        Command::Show => "show\n",
        Command::Quit => "quit\n",
    };
    s.write_all(msg.as_bytes()).is_ok()
}

/// Becomes the primary instance: listens for commands on a thread.
pub fn listen() -> std::io::Result<async_channel::Receiver<Command>> {
    let path = socket_path();
    // stale socket from a crash
    if path.exists() && UnixStream::connect(&path).is_err() {
        let _ = std::fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path)?;
    let (tx, rx) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("scriba-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                let _ = BufReader::new(stream).read_line(&mut line);
                let cmd = match line.trim() {
                    "toggle" => Command::Toggle,
                    "show" => Command::Show,
                    "quit" => Command::Quit,
                    _ => continue,
                };
                if tx.send_blocking(cmd).is_err() {
                    break;
                }
            }
        })?;
    Ok(rx)
}

pub fn cleanup() {
    let _ = std::fs::remove_file(socket_path());
}

/// Registers Super+Shift+N → `scriba --toggle` as a GNOME custom shortcut.
pub fn install_gnome_shortcut() -> anyhow::Result<()> {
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
    Ok(())
}
