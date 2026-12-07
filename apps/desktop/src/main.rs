// Windows: GUI program, no console window (see platform::attach_console).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod auth;
mod config;
mod editor;
mod fonts;
mod ipc;
mod platform;
mod store;
mod sync;
mod theme;

use gpui::{
    App, AppContext as _, Application, Bounds, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowKind, WindowOptions, px, size,
};

const HELP: &str = "scriba — lightweight synced notes

USAGE:
  scriba                      open (or focus) Scriba
  scriba --toggle             open Scriba, or reduce it if it is running
  scriba --minimized          start reduced
  scriba --quit               save and close the running instance
  scriba --install-shortcut   bind Super+Shift+N to `scriba --toggle` (GNOME;
                              on Windows Win+Shift+N works while Scriba runs)

ENV:
  SCRIBA_OFFLINE=1            skip sign-in, local notes only
  SCRIBA_CONVEX_URL, SCRIBA_CONVEX_SITE_URL, SCRIBA_WEB_URL
  RUST_LOG=info               logging
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        platform::attach_console();
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return;
    }
    if args.iter().any(|a| a == "--install-shortcut") {
        match platform::install_shortcut() {
            Ok(msg) => println!("{msg}"),
            Err(e) => {
                eprintln!("could not install the shortcut: {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--quit") {
        // nothing running is fine too
        ipc::send(ipc::Command::Quit);
        return;
    }
    let toggle = args.iter().any(|a| a == "--toggle");
    let minimized = args.iter().any(|a| a == "--minimized");

    // Single instance: hand the request to the running one.
    if ipc::send(if toggle {
        ipc::Command::Toggle
    } else {
        ipc::Command::Show
    }) {
        return;
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    // Both aws-lc-rs and ring end up enabled in rustls (reqwest vs
    // tokio-tungstenite): without an explicit default it panics on the first
    // TLS connection, killing the Convex websocket worker.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    // Commands from other launches (`--toggle`, `--quit`) and the global
    // hotkey (Windows) all arrive on this channel.
    let (cmd_tx, cmd_rx) = async_channel::unbounded();
    if let Err(e) = ipc::listen(cmd_tx.clone()) {
        log::warn!("single-instance channel unavailable: {e}");
    }
    platform::register_hotkey(cmd_tx);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("scriba-sync")
        .enable_all()
        .build()
        .expect("tokio runtime");
    let rt = runtime.handle().clone();

    Application::new().run(move |cx: &mut App| {
        fonts::register(cx);
        cx.bind_keys(editor::view::bindings());
        cx.bind_keys(app::bindings());

        let win_size = size(px(theme::WINDOW_W), px(theme::WINDOW_H));
        let bounds = Bounds::centered(None, win_size, cx);

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::Normal,
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            app_id: Some("scriba".into()),
            window_min_size: Some(size(px(260.), px(220.))),
            window_decorations: Some(WindowDecorations::Client),
            // transparent so the rounded corners show the desktop behind
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };

        let cmd_rx = cmd_rx.clone();
        let rt = rt.clone();
        let window = cx
            .open_window(options, move |window, cx| {
                window.set_window_title("Scriba");
                cx.new(|cx| app::Scriba::new(rt, cmd_rx, window, cx))
            })
            .expect("open window");
        window
            .update(cx, |_, window, cx| {
                platform::init_window(window);
                if minimized {
                    window.minimize_window();
                } else {
                    cx.activate(true);
                }
            })
            .ok();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
    });

    ipc::cleanup();
    drop(runtime);
}
