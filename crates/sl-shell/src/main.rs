//! Starlight shell: Win32 window + DirectComposition + WebView2 (composition).
//!
//! Environment:
//! * `STARLIGHT_DEV=1`  — load the UI from `http://localhost:5173` (Vite).
//! * `STARLIGHT_DEMO=1` — six live pages in a grid, one animated (no UI needed).
//! * `STARLIGHT_DEMO_FOCUS=1` — the demo also cycles an animated focus mode.
//! * `STARLIGHT_DB` — override the database path (`%LOCALAPPDATA%\Starlight\starlight.db`).
//! * `STARLIGHT_EXIT_AFTER=<s>` — close cleanly after N seconds (tests).
//! * `STARLIGHT_UI_DIR` — override the `ui/dist` folder.
//! * `RUST_LOG` — log filter (default `info`).

#![windows_subsystem = "windows"]

mod adblock_host;
mod app;
mod bridge;
mod builtin_widgets;
mod demo;
mod drop_target;
mod extensions_host;
mod icon;
mod import_host;
mod input;
mod pacing;
mod picker;
mod store_host;
mod system_integration;
mod uia;
mod widget_host;
mod widget_net;
mod widget_pool;
mod window;

use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MB_ICONERROR, MB_OK, MSG, MessageBoxW, SW_SHOW, ShowWindow, TranslateMessage,
};
use windows::core::{HSTRING, w};

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn main() {
    attach_parent_console();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_ansi(false)
        .init();
    system_integration::startup();

    if let Err(e) = run() {
        tracing::error!("error fatal: {e:#}");
        let text = HSTRING::from(format!("Starlight no pudo arrancar:\n\n{e:#}"));
        unsafe { MessageBoxW(None, &text, w!("Starlight"), MB_OK | MB_ICONERROR) };
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let flags = app::Flags {
        dev: env_flag("STARLIGHT_DEV"),
        demo: env_flag("STARLIGHT_DEMO"),
        demo_focus: env_flag("STARLIGHT_DEMO_FOCUS"),
        exit_after_secs: std::env::var("STARLIGHT_EXIT_AFTER").ok().and_then(|v| v.parse().ok()),
    };
    tracing::info!(dev = flags.dev, demo = flags.demo, "Starlight arrancando");

    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_err() {
            tracing::warn!("no se pudo activar DPI por monitor v2");
        }
        // OLE (STA COM + drag & drop) for RegisterDragDrop.
        OleInitialize(None)?;
    }

    window::register_class(Some(app::wndproc))?;
    let hwnd = window::create("Starlight")?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let app = app::App::new(hwnd, &flags)?;
    app::App::install(app);
    app::install_launch_handler(hwnd);
    // Anything queued while the app was being built gets processed now.
    app::wake(hwnd);

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    app::App::uninstall();
    unsafe { OleUninitialize() };
    tracing::info!("Starlight terminado");
    Ok(())
}

/// With `windows_subsystem = "windows"` there is no console; when launched from
/// a terminal, attach to it so logs are visible.
fn attach_parent_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
