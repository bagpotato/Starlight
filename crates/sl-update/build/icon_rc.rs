//! Compiles `brand/windows/starlight.ico` into a `.res` linked into the
//! crate's binaries (`1 ICON`). Shared by the `sl-update` and `sl-shell` build
//! scripts (`#[path]` include) and unit-tested from `sl-update`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Converts a (possibly verbatim) Windows path to the form `rc.exe` expects in
/// a quoted `ICON` statement: `\\?\C:\x` -> `C:/x`, `\\?\UNC\srv\sh\x` ->
/// `//srv/sh/x`; quotes are escaped.
pub fn rc_path_literal(p: &str) -> String {
    let plain = if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = p.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        p.to_owned()
    };
    plain.replace('\\', "/").replace('"', "\\\"")
}

/// Windows Kits `bin\<ver>\<arch>` folder names usable on `host` (a target
/// triple), preferred first.
pub fn kit_arch_dirs(host: &str) -> &'static [&'static str] {
    let arch = host.split('-').next().unwrap_or("");
    match arch {
        "aarch64" | "arm64ec" => &["arm64", "x64", "x86"],
        "i686" | "i586" | "x86" => &["x86"],
        _ => &["x64", "x86"],
    }
}

fn version_key(name: &str) -> Vec<u64> {
    name.split('.').map(|s| s.parse().unwrap_or(0)).collect()
}

pub fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let host = env::var("HOST").unwrap_or_default();
    let arches = kit_arch_dirs(&host);

    let mut roots = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(pf) = env::var(var) {
            roots.push(Path::new(&pf).join("Windows Kits").join("10").join("bin"));
        }
    }

    // (arch preference, version) -> best: newest SDK of the preferred arch.
    let mut best: Option<(usize, Vec<u64>, PathBuf)> = None;
    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let ver = version_key(&entry.file_name().to_string_lossy());
            for (rank, arch) in arches.iter().enumerate() {
                let candidate = entry.path().join(arch).join("rc.exe");
                if !candidate.is_file() {
                    continue;
                }
                let better = match &best {
                    None => true,
                    Some((r, v, _)) => rank < *r || (rank == *r && ver > *v),
                };
                if better {
                    best = Some((rank, ver.clone(), candidate));
                }
            }
        }
    }
    best.map(|(_, _, p)| p)
}

/// Compiles the icon resource and links it into the binaries.
/// `STARLIGHT_SKIP_ICON_RC=1` skips the icon resource: lets a non-Windows host
/// `cargo check --target x86_64-pc-windows-msvc` (no `rc.exe` there).
pub fn skip_icon() -> bool {
    println!("cargo:rerun-if-env-changed=STARLIGHT_SKIP_ICON_RC");
    env::var("STARLIGHT_SKIP_ICON_RC").is_ok_and(|v| v == "1")
}

pub fn compile_icon(manifest_dir: &Path, out_dir: &Path) {
    if skip_icon() {
        return;
    }
    let ico_path = manifest_dir
        .join("..")
        .join("..")
        .join("brand")
        .join("windows")
        .join("starlight.ico");
    let ico_canonical = fs::canonicalize(&ico_path)
        .unwrap_or_else(|e| panic!("No se encontró el icono en {}: {e}", ico_path.display()));
    println!("cargo:rerun-if-changed={}", ico_canonical.display());

    let ico_clean = rc_path_literal(&ico_canonical.to_string_lossy());
    let rc_path = out_dir.join("starlight-icon.rc");
    let res_path = out_dir.join("starlight-icon.res");

    fs::write(&rc_path, format!("1 ICON \"{ico_clean}\"\n"))
        .unwrap_or_else(|e| panic!("No se pudo escribir {}: {e}", rc_path.display()));

    let rc_exe = find_rc_exe().expect("No se encontró rc.exe en PATH ni en Windows Kits");
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .unwrap_or_else(|e| panic!("Error al ejecutar {}: {e}", rc_exe.display()));

    assert!(status.success(), "rc.exe falló con código {:?}", status.code());
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}
