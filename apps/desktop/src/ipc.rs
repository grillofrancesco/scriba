//! Single instance. A second launch hands its request to the running
//! instance and exits; the transport is OS-specific (see `platform`).

use crate::platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Bring the window to the front (plain second launch).
    Show,
    /// Save and exit (installer / uninstaller).
    Quit,
}

impl Command {
    fn as_str(self) -> &'static str {
        match self {
            Command::Show => "show",
            Command::Quit => "quit",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "show" => Command::Show,
            "quit" => Command::Quit,
            _ => return None,
        })
    }
}

/// Sends `cmd` to a running instance. Returns false if none is running.
pub fn send(cmd: Command) -> bool {
    platform::ipc_send(format!("{}\n", cmd.as_str()).as_bytes())
}

/// Becomes the primary instance: forwards received commands to `tx`.
pub fn listen(tx: async_channel::Sender<Command>) -> std::io::Result<()> {
    platform::ipc_listen(move |line| match Command::parse(line) {
        Some(cmd) => tx.send_blocking(cmd).is_ok(),
        None => true,
    })
}

pub fn cleanup() {
    platform::ipc_cleanup();
}
