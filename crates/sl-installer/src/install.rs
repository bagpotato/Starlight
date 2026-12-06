//! Per-user Windows install, uninstall, shortcuts, folder picker, and registry helpers.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use anyhow::{Context, bail};
use serde::Serialize;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteTreeW, RegSetKeyValueW,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, FOS_FORCEFILESYSTEM,
    FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellLinkW, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHGetKnownFolderPath, SIGDN_FILESYSPATH, ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_SHOWNORMAL};
use windows::core::{HSTRING, Interface, PCWSTR, w};

use crate::payload;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const UNINST_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Starlight";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub install_dir: PathBuf,
    pub desktop_shortcut: bool,
    pub make_default: bool,
    pub preview: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum InstallerEvent {
    Progress { percent: u8, stage: String },
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let ptr = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = ptr.to_string().ok();
        CoTaskMemFree(Some(ptr.0 as *const _));
        s.map(PathBuf::from).filter(|p| p.is_absolute())
    }
}

pub fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| known_folder(&FOLDERID_LocalAppData))
}

pub fn default_install_dir() -> PathBuf {
    local_app_data()
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
        .join("Programs")
        .join("Starlight")
}

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    known_folder(&FOLDERID_Programs).map(|p| p.join("Starlight.lnk"))
}

pub fn desktop_shortcut_path() -> Option<PathBuf> {
    known_folder(&FOLDERID_Desktop).map(|p| p.join("Starlight.lnk"))
}

pub fn is_starlight_running() -> bool {
    unsafe { FindWindowW(w!("StarlightWindow"), None).is_ok() }
}

/// Opens the native Windows folder picker on the caller's STA thread.
pub fn pick_folder(owner: HWND, initial: &Path) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        let title = HSTRING::from("Elige la carpeta de instalación de Starlight");
        let _ = dialog.SetTitle(&title);
        if initial.exists() {
            let init_w = HSTRING::from(initial.as_os_str());
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, windows::Win32::UI::Shell::IShellItem>(
                &init_w,
                None,
            ) {
                let _ = dialog.SetFolder(&item);
            }
        }
        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        let chosen = PathBuf::from(text?);
        if chosen
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("Starlight"))
        {
            Some(chosen)
        } else {
            Some(chosen.join("Starlight"))
        }
    }
}

pub fn create_shortcut(
    lnk_path: &Path,
    target: &Path,
    working_dir: &Path,
    description: &str,
) -> anyhow::Result<()> {
    if let Some(parent) = lnk_path.parent() {
        fs::create_dir_all(parent)?;
    }
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let res = (|| -> anyhow::Result<()> {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let target_w = HSTRING::from(target.as_os_str());
            let dir_w = HSTRING::from(working_dir.as_os_str());
            let desc_w = HSTRING::from(description);
            link.SetPath(&target_w)?;
            link.SetWorkingDirectory(&dir_w)?;
            link.SetIconLocation(&target_w, 0)?;
            link.SetDescription(&desc_w)?;

            let persist: IPersistFile = link.cast()?;
            let lnk_w = HSTRING::from(lnk_path.as_os_str());
            persist.Save(&lnk_w, true)?;
            Ok(())
        })();
        if hr.is_ok() {
            CoUninitialize();
        }
        res
    }
}

fn reg_set_sz(subkey: &str, name: &str, value: &str) -> anyhow::Result<()> {
    let subkey_w = HSTRING::from(subkey);
    let name_w = HSTRING::from(name);
    let mut wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe {
        std::slice::from_raw_parts(wide.as_mut_ptr() as *const u8, wide.len() * 2)
    };
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &subkey_w,
            &name_w,
            REG_SZ.0,
            Some(bytes.as_ptr() as *const _),
            bytes.len() as u32,
        )
    };
    if status.0 != 0 {
        bail!("Error de registro ({subkey}\\{name}): win32={}", status.0);
    }
    Ok(())
}

fn reg_set_dword(subkey: &str, name: &str, value: u32) -> anyhow::Result<()> {
    let subkey_w = HSTRING::from(subkey);
    let name_w = HSTRING::from(name);
    let bytes = value.to_le_bytes();
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &subkey_w,
            &name_w,
            REG_DWORD.0,
            Some(bytes.as_ptr() as *const _),
            bytes.len() as u32,
        )
    };
    if status.0 != 0 {
        bail!("Error de registro ({subkey}\\{name}): win32={}", status.0);
    }
    Ok(())
}

pub fn run_install(
    opts: InstallOptions,
    emit: impl Fn(InstallerEvent),
) -> anyhow::Result<PathBuf> {
    if is_starlight_running() {
        bail!("Cierra Starlight para continuar con la instalación.");
    }

    if opts.preview {
        let stages = [
            (8u8, "Preparando el jardín editorial…"),
            (24, "Desempaquetando starlight.exe…"),
            (46, "Copiando interfaz y widgets integrados…"),
            (68, "Configurando lanzador y actualizaciones…"),
            (84, "Creando accesos directos…"),
            (95, "Registrando navegador en Windows…"),
            (100, "Instalación lista (vista previa)"),
        ];
        for (percent, stage) in stages {
            emit(InstallerEvent::Progress {
                percent,
                stage: (*stage).to_owned(),
            });
            thread::sleep(Duration::from_millis(360));
        }
        return Ok(opts.install_dir);
    }

    let current_exe = std::env::current_exe().context("No se pudo localizar el instalador")?;
    if !payload::has_embedded_payload(&current_exe) {
        bail!(
            "Este ejecutable no tiene el paquete incrustado. Compílalo con installer\\build.ps1 o pruébalo con --preview."
        );
    }

    let dir = opts.install_dir;
    emit(InstallerEvent::Progress {
        percent: 4,
        stage: "Preparando carpeta de destino…".into(),
    });

    payload::extract_payload(&current_exe, &dir, |pct, stage| {
        emit(InstallerEvent::Progress {
            percent: pct.max(5),
            stage: stage.to_owned(),
        });
    })?;

    let _ = fs::remove_file(dir.join("next"));
    let _ = fs::remove_file(dir.join("blocked"));

    emit(InstallerEvent::Progress {
        percent: 78,
        stage: "Instalando desinstalador…".into(),
    });
    let uninstall_exe = dir.join("Uninstall.exe");
    payload::write_stripped_uninstaller(&current_exe, &uninstall_exe)?;

    let launcher = dir.join("Starlight.exe");

    emit(InstallerEvent::Progress {
        percent: 84,
        stage: "Creando accesos directos…".into(),
    });
    if let Some(sm) = start_menu_shortcut_path() {
        let _ = create_shortcut(&sm, &launcher, &dir, "Starlight");
    }
    if opts.desktop_shortcut {
        if let Some(dt) = desktop_shortcut_path() {
            let _ = create_shortcut(&dt, &launcher, &dir, "Starlight");
        }
    }

    emit(InstallerEvent::Progress {
        percent: 92,
        stage: "Registrando Starlight como navegador…".into(),
    });
    if launcher.is_file() {
        let mut reg_cmd = Command::new(&launcher);
        reg_cmd.arg(if opts.make_default {
            "--make-default"
        } else {
            "--register"
        });
        let _ = reg_cmd.creation_flags(CREATE_NO_WINDOW).status();
    }

    emit(InstallerEvent::Progress {
        percent: 97,
        stage: "Escribiendo entrada en Aplicaciones instaladas…".into(),
    });
    let dir_str = dir.to_string_lossy();
    let icon_str = format!("\"{}\",0", launcher.display());
    let uninst_str = format!("\"{}\" --uninstall", uninstall_exe.display());
    let quiet_uninst_str = format!("\"{}\" --uninstall /S", uninstall_exe.display());
    reg_set_sz(UNINST_SUBKEY, "DisplayName", "Starlight")?;
    reg_set_sz(UNINST_SUBKEY, "DisplayVersion", APP_VERSION)?;
    reg_set_sz(UNINST_SUBKEY, "Publisher", "Starlight")?;
    reg_set_sz(UNINST_SUBKEY, "DisplayIcon", &icon_str)?;
    reg_set_sz(UNINST_SUBKEY, "InstallLocation", &dir_str)?;
    reg_set_sz(UNINST_SUBKEY, "UninstallString", &uninst_str)?;
    reg_set_sz(UNINST_SUBKEY, "QuietUninstallString", &quiet_uninst_str)?;
    reg_set_dword(UNINST_SUBKEY, "NoModify", 1)?;
    reg_set_dword(UNINST_SUBKEY, "NoRepair", 1)?;

    emit(InstallerEvent::Progress {
        percent: 100,
        stage: "¡Instalación completada!".into(),
    });

    Ok(dir)
}

pub fn run_uninstall(
    install_dir: &Path,
    remove_user_data: bool,
    emit: impl Fn(InstallerEvent),
) -> anyhow::Result<()> {
    if is_starlight_running() {
        bail!("Cierra Starlight antes de desinstalarlo.");
    }

    emit(InstallerEvent::Progress {
        percent: 18,
        stage: "Eliminando registro de navegador…".into(),
    });
    let launcher = install_dir.join("Starlight.exe");
    if launcher.is_file() {
        let _ = Command::new(&launcher)
            .arg("--unregister")
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }

    emit(InstallerEvent::Progress {
        percent: 42,
        stage: "Quitando accesos directos…".into(),
    });
    if let Some(sm) = start_menu_shortcut_path() {
        let _ = fs::remove_file(sm);
    }
    if let Some(dt) = desktop_shortcut_path() {
        let _ = fs::remove_file(dt);
    }

    emit(InstallerEvent::Progress {
        percent: 68,
        stage: "Eliminando archivos de Starlight…".into(),
    });
    if let Ok(entries) = fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("app-") && entry.path().is_dir() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    for f in ["Starlight.exe", "current", "previous", "next", "blocked"] {
        let _ = fs::remove_file(install_dir.join(f));
    }

    if remove_user_data {
        emit(InstallerEvent::Progress {
            percent: 84,
            stage: "Borrando datos locales de usuario…".into(),
        });
        if let Some(local) = local_app_data() {
            let _ = fs::remove_dir_all(local.join("Starlight"));
        }
    }

    emit(InstallerEvent::Progress {
        percent: 94,
        stage: "Limpiando entrada del sistema…".into(),
    });
    let key_w = HSTRING::from(UNINST_SUBKEY);
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &key_w) };

    // Defer deletion of running Uninstall.exe & empty folder cleanly.
    let self_uninst = install_dir.join("Uninstall.exe");
    let script = format!(
        "ping 127.0.0.1 -n 2 > nul & del /f /q \"{}\" > nul 2>&1 & rmdir \"{}\" > nul 2>&1",
        self_uninst.display(),
        install_dir.display()
    );
    let _ = Command::new("cmd.exe")
        .args(["/C", &script])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();

    emit(InstallerEvent::Progress {
        percent: 100,
        stage: "Starlight desinstalado correctamente.".into(),
    });

    Ok(())
}

pub fn launch_starlight(install_dir: &Path, make_default: bool, preview: bool) -> anyhow::Result<()> {
    if preview {
        return Ok(());
    }
    let launcher = install_dir.join("Starlight.exe");
    if !launcher.is_file() {
        bail!("No se encontró {}", launcher.display());
    }
    let exe_w = HSTRING::from(launcher.as_os_str());
    let dir_w = HSTRING::from(install_dir.as_os_str());
    let params = if make_default {
        Some(HSTRING::from("--make-default"))
    } else {
        None
    };
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &exe_w,
            params.as_ref().map(|p| PCWSTR(p.as_ptr())).unwrap_or(PCWSTR::null()),
            &dir_w,
            SW_SHOWNORMAL,
        );
    }
    Ok(())
}
