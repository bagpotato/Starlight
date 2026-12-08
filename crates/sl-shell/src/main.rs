//! Starlight shell: the browser executable (`starlight`).
//!
//! Shared modules (all platforms): `bridge` (UI <-> host IPC), `store_host`,
//! `widget_host`, `import_host`, `adblock_host`, `extensions_host`, ...
//! Platform modules: `platform::win32` (Windows) and `platform::linux` (Linux).
//!
//! Environment:
//! * `STARLIGHT_DEV=1`  — load the UI from `http://localhost:5173` (Vite).
//! * `STARLIGHT_DEMO=1` — six live pages in a grid, one animated (no UI needed).
//! * `STARLIGHT_DEMO_FOCUS=1` — the demo also cycles an animated focus mode.
//! * `STARLIGHT_DB` — override the database path (default: in the per-user data folder).
//! * `STARLIGHT_EXIT_AFTER=<s>` — close cleanly after N seconds (tests).
//! * `STARLIGHT_UI_DIR` — override the `ui/dist` folder.
//! * `RUST_LOG` — log filter (default `info`).

#![cfg_attr(windows, windows_subsystem = "windows")]

mod adblock_host;
mod bridge;
mod builtin_widgets;
mod demo;
mod extensions_host;
mod import_host;
mod launch;
mod platform;
mod store_host;
mod sysmetrics;
mod widget_host;
mod widget_net;
mod widget_pool;

/// Start-up switches (environment).
pub struct Flags {
    pub dev: bool,
    pub demo: bool,
    pub demo_focus: bool,
    pub exit_after_secs: Option<u64>,
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn main() {
    platform::early_init();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_ansi(false)
        .init();
    platform::startup();

    let flags = Flags {
        dev: env_flag("STARLIGHT_DEV"),
        demo: env_flag("STARLIGHT_DEMO"),
        demo_focus: env_flag("STARLIGHT_DEMO_FOCUS"),
        exit_after_secs: std::env::var("STARLIGHT_EXIT_AFTER").ok().and_then(|v| v.parse().ok()),
    };
    tracing::info!(dev = flags.dev, demo = flags.demo, "Starlight arrancando");
    if let Err(e) = platform::run(flags) {
        tracing::error!("error fatal: {e:#}");
        platform::fatal(&format!("Starlight no pudo arrancar:\n\n{e:#}"));
        std::process::exit(1);
    }
    tracing::info!("Starlight terminado");
}
