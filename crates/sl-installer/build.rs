//! Compiles `brand/windows/installer.ico` into `starlight-installer.exe`.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[allow(dead_code)]
#[path = "../sl-update/build/icon_rc.rs"]
mod icon_rc;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || icon_rc::skip_icon() {
        return;
    }
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    let mut ico_path = manifest_dir
        .join("..")
        .join("..")
        .join("brand")
        .join("windows")
        .join("installer.ico");
    if !ico_path.is_file() {
        ico_path = manifest_dir
            .join("..")
            .join("..")
            .join("brand")
            .join("windows")
            .join("starlight.ico");
    }

    let ico_canonical = fs::canonicalize(&ico_path)
        .unwrap_or_else(|e| panic!("No se encontró el icono en {}: {e}", ico_path.display()));
    println!("cargo:rerun-if-changed={}", ico_canonical.display());

    let ico_clean = icon_rc::rc_path_literal(&ico_canonical.to_string_lossy());
    let rc_path = out_dir.join("installer-icon.rc");
    let res_path = out_dir.join("installer-icon.res");

    fs::write(&rc_path, format!("1 ICON \"{ico_clean}\"\n"))
        .unwrap_or_else(|e| panic!("No se pudo escribir {}: {e}", rc_path.display()));

    let rc_exe = icon_rc::find_rc_exe().expect("No se encontró rc.exe en PATH ni en Windows Kits");
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .unwrap_or_else(|e| panic!("No se pudo ejecutar {}: {e}", rc_exe.display()));
    assert!(status.success(), "rc.exe falló con estado {status}");

    println!("cargo:rustc-link-arg-bin=starlight-installer={}", res_path.display());
}
