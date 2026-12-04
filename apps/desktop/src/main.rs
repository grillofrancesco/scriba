mod app;
mod auth;
mod config;
mod editor;
mod fonts;
mod ipc;
mod store;
mod sync;
mod theme;

use gpui::{
    App, AppContext as _, Application, Bounds, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowKind, WindowOptions, point, px, size,
};

const HELP: &str = "scriba — lightweight synced notes

USAGE:
  scriba                      open (or focus) Scriba
  scriba --toggle             open Scriba, or reduce it if it is running
  scriba --install-shortcut   bind Super+Shift+N to `scriba --toggle` (GNOME)

ENV:
  SCRIBA_OFFLINE=1            skip sign-in, local notes only
  SCRIBA_X11=1                run through XWayland (lets the window sit in
                              the bottom-right corner, above other windows)
  SCRIBA_CONVEX_URL, SCRIBA_CONVEX_SITE_URL, SCRIBA_WEB_URL
  RUST_LOG=info               logging
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return;
    }
    if args.iter().any(|a| a == "--install-shortcut") {
        match ipc::install_gnome_shortcut() {
            Ok(()) => println!("Super+Shift+N now toggles Scriba."),
            Err(e) => {
                eprintln!("could not install the shortcut: {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    let toggle = args.iter().any(|a| a == "--toggle");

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

    if std::env::var("SCRIBA_X11").is_ok_and(|v| v == "1") {
        // Safety: single-threaded at this point.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    }
    let x11 = std::env::var_os("WAYLAND_DISPLAY").is_none();

    let ipc_rx = match ipc::listen() {
        Ok(rx) => Some(rx),
        Err(e) => {
            log::warn!("single-instance socket unavailable: {e}");
            None
        }
    };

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
        // Bottom-right corner. Wayland compositors ignore client positions;
        // X11 honours it (see docs/desktop.md).
        let bounds = cx
            .primary_display()
            .map(|d| {
                let b = d.bounds();
                let m = px(theme::WINDOW_MARGIN);
                Bounds::new(
                    point(
                        b.right() - win_size.width - m,
                        b.bottom() - win_size.height - m - px(32.),
                    ),
                    win_size,
                )
            })
            .unwrap_or_else(|| Bounds::centered(None, win_size, cx));

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: true,
            show: true,
            kind: if x11 {
                WindowKind::PopUp
            } else {
                WindowKind::Normal
            },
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

        let ipc_rx = ipc_rx.clone();
        let rt = rt.clone();
        let window = cx
            .open_window(options, move |window, cx| {
                window.set_window_title("Scriba");
                cx.new(|cx| app::Scriba::new(rt, ipc_rx, window, cx))
            })
            .expect("open window");
        window.update(cx, |_, _, cx| cx.activate(true)).ok();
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
