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

#![windows_subsystem = "windows"]

use std::ffi::OsString;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime};

use sl_update::layout::InstallLayout;
use sl_update::webview2;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_YESNO, MessageBoxW, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, w};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const HEALTH_WINDOW: Duration = Duration::from_secs(15);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 3600);
const MAINTENANCE_FLAGS: [&str; 3] = ["--register", "--unregister", "--make-default"];

fn main() {
    let Some(root) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        std::process::exit(1);
    };
    let mut args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let layout = InstallLayout::new(&root);

    if args.first().is_some_and(|a| a == "--background-update") {
        std::process::exit(background_update(&root));
    }
    if args.first().is_some_and(|a| a == "--rollback") {
        args.remove(0);
        match layout.rollback() {
            Ok(v) => log(&format!("rollback manual a {v}")),
            Err(e) => log(&format!("rollback manual falló: {e}")),
        }
    }

    // Installer hooks: run the current app synchronously, propagate its exit
    // code, no update switch / runtime prompt / background check.
    if args
        .first()
        .is_some_and(|a| MAINTENANCE_FLAGS.iter().any(|f| a == f))
    {
        let code = layout
            .launch_target()
            .and_then(|(_, exe)| Command::new(exe).args(&args).status().ok())
            .and_then(|s| s.code())
            .unwrap_or(1);
        std::process::exit(code);
    }

    let switched = layout.apply_pending().unwrap_or_else(|e| {
        log(&format!(
            "no se pudo aplicar la actualización pendiente: {e}"
        ));
        None
    });
    if let Some(s) = &switched {
        log(&format!(
            "actualizado {:?} -> {}",
            s.from.as_ref().map(ToString::to_string),
            s.to
        ));
    }

    if webview2::runtime_version().is_none() {
        offer_webview2();
        std::process::exit(2);
    }

    let Some((version, exe)) = layout.launch_target() else {
        message(&format!(
            "La instalación de Starlight en {} está incompleta. Reinstala Starlight.",
            root.display()
        ));
        std::process::exit(1);
    };
    let child = match spawn(&exe, &args) {
        Ok(c) => c,
        Err(e) => {
            log(&format!("no se pudo iniciar {}: {e}", exe.display()));
            rollback_and_relaunch(&layout, &args);
            return;
        }
    };

    if switched.is_some() && failed_early(child) {
        log(&format!(
            "{version} falló al arrancar: volviendo a la versión anterior"
        ));
        rollback_and_relaunch(&layout, &args);
        return;
    }
    layout.prune();
    maybe_spawn_background_update(&root);
}

fn spawn(exe: &Path, args: &[OsString]) -> std::io::Result<Child> {
    Command::new(exe)
        .args(args)
        .current_dir(exe.parent().unwrap_or(exe))
        .spawn()
}

/// True if the child exits with a non-zero code within the health window.
/// Exit code 0 (e.g. forwarded to an existing instance) counts as healthy.
fn failed_early(mut child: Child) -> bool {
    let start = Instant::now();
    while start.elapsed() < HEALTH_WINDOW {
        match child.try_wait() {
            Ok(Some(status)) => return !status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(250)),
            Err(_) => return false,
        }
    }
    false
}

fn rollback_and_relaunch(layout: &InstallLayout, args: &[OsString]) {
    match layout.rollback() {
        Ok(v) => {
            let exe = layout.app_exe(&v);
            if let Err(e) = spawn(&exe, args) {
                message(&format!("Starlight no pudo arrancar ({e})."));
            }
        }
        Err(e) => message(&format!(
            "Starlight no pudo arrancar y no hay versión anterior: {e}"
        )),
    }
}

fn offer_webview2() {
    let text = HSTRING::from(
        "Starlight necesita Microsoft Edge WebView2 Runtime, que no está instalado.\n\n\
         ¿Abrir la página de descarga de Microsoft (instalador Evergreen)?",
    );
    let r = unsafe { MessageBoxW(None, &text, w!("Starlight"), MB_YESNO | MB_ICONWARNING) };
    if r == IDYES {
        let url = HSTRING::from(webview2::BOOTSTRAPPER_URL);
        unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
    }
}

fn message(text: &str) {
    log(text);
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Starlight"),
            MB_OK | MB_ICONERROR,
        )
    };
}

fn updates_dir() -> Option<PathBuf> {
    sl_update::default_download_dir()
}

fn log(line: &str) {
    let Some(dir) = updates_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("launcher.log"))
    {
        let t = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{t}] {line}");
    }
}

fn maybe_spawn_background_update(root: &Path) {
    if std::env::var_os("STARLIGHT_NO_UPDATE").is_some_and(|v| v == "1") {
        return;
    }
    let Some(dir) = updates_dir() else { return };
    let stamp = dir.join("last-check");
    let recent = std::fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < CHECK_EVERY);
    if recent {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&stamp, b"");
    let me = root.join(sl_update::layout::LAUNCHER_EXE);
    let _ = Command::new(me)
        .arg("--background-update")
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
}

#[cfg(feature = "net")]
fn background_update(root: &Path) -> i32 {
    let Some(dir) = updates_dir() else { return 1 };
    let http = match sl_update::http::ReqwestClient::new() {
        Ok(h) => h,
        Err(e) => {
            log(&format!("actualizador: {e}"));
            return 1;
        }
    };
    let updater = sl_update::Updater::new(&http, root, dir);
    match updater.run() {
        Ok(o) => {
            log(&format!("actualizador: {o:?}"));
            0
        }
        Err(e) => {
            log(&format!("actualizador: {e}"));
            1
        }
    }
}

#[cfg(not(feature = "net"))]
fn background_update(_root: &Path) -> i32 {
    log("actualizador compilado sin la feature `net`");
    1
}
