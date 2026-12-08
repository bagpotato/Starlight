//! Launcher stub, installed as `<install>\Starlight.exe`.
//!
//! * Applies a staged update (`next` → `current`, old one kept as `previous`).
//! * Checks the WebView2 Evergreen runtime; offers Microsoft's bootstrapper.
//! * Starts `app-<current>\starlight.exe` with the same arguments.
//! * Right after a switch, waits a few seconds: if the new version exits with
//!   an error, rolls back to `previous` and starts that instead.
//! * At most once a day spawns `Starlight.exe --background-update` (detached),
//!   which checks the signed feed and stages the next version.
//!
//! `--rollback` forces a rollback before launching. `STARLIGHT_NO_UPDATE=1`
//! disables the background check.
//!
//! Windows only: on Linux the browser is updated by the package manager and
//! this binary just says so.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("starlight-launcher solo se usa en Windows; en Linux ejecuta `starlight` directamente.");
    std::process::exit(2);
}

#[cfg(windows)]
include!("win32.rs");
