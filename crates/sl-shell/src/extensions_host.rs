//! Unpacked browser extensions: inspection and the installed copy (PLAN §7, "Extensiones").
//!
//! WebView2 has **no Chrome Web Store**: only unpacked extension folders can be loaded
//! (`ICoreWebView2Profile7::AddBrowserExtension`). The folder the user picks is never loaded
//! in place: it is validated ([`inspect_folder`]: absolute local path, no links/junctions,
//! safe names, size limits, a real `manifest.json`), then copied under the host-owned
//! `%LOCALAPPDATA%\Starlight\extensions\<profile>\<n>` ([`copy_into_root`]) and only that copy
//! is handed to WebView2 and recorded with `sl_core::Extensions::add_in` (which re-checks it
//! lies inside the root). Removing an extension deletes the copy ([`remove_copy`]), again
//! only if it really is under the root.
//!
//! Everything here is plain file-system code (no WebView2), unit tested below.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::Value;
use sl_ipc::{ExtensionPreview, RpcError, codes};

/// Limits of an unpacked extension folder.
pub const MAX_FILES: usize = 4000;
pub const MAX_TOTAL_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_DEPTH: usize = 24;
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

fn invalid(msg: impl Into<String>) -> RpcError {
    RpcError::new("invalidExtension", msg)
}

/// A validated source folder: its files (relative paths), sizes and inspected manifest.
#[derive(Debug, Clone)]
pub struct SourceFolder {
    pub root: PathBuf,
    pub files: Vec<(PathBuf, u64)>,
    pub bytes: u64,
    pub manifest_bytes: Vec<u8>,
    pub manifest_name: String,
}

/// A file/directory name that is safe to recreate under our root: no control characters,
/// no reserved DOS names, no trailing dot/space, no ADS.
fn safe_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 255 || name == "." || name == ".." {
        return false;
    }
    if name.chars().any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\\' | '/')) {
        return false;
    }
    if name.ends_with(['.', ' ']) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let dos = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    !dos
}

/// Walks `dir` without following links: every entry must be a plain file or directory
/// (symlinks and junctions are refused) with a safe name, within the limits.
pub fn scan_folder(dir: &Path) -> Result<SourceFolder, RpcError> {
    let meta = std::fs::symlink_metadata(dir).map_err(|_| invalid("la carpeta no existe"))?;
    if !meta.is_dir() || meta.file_type().is_symlink() || is_reparse_point(&meta) {
        return Err(invalid("la ruta no es una carpeta"));
    }
    let mut files = Vec::new();
    let mut bytes = 0u64;
    let mut stack = vec![(dir.to_path_buf(), PathBuf::new(), 0usize)];
    while let Some((abs, rel, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(invalid("la carpeta tiene demasiados niveles"));
        }
        let entries = std::fs::read_dir(&abs).map_err(|_| invalid("no se pudo leer la carpeta"))?;
        for entry in entries {
            let entry = entry.map_err(|_| invalid("no se pudo leer la carpeta"))?;
            let name = entry.file_name();
            let name = name.to_str().ok_or_else(|| invalid("nombre de archivo no válido (no UTF-8)"))?;
            if !safe_name(name) {
                return Err(invalid(format!("nombre de archivo no permitido: {name}")));
            }
            let m = std::fs::symlink_metadata(entry.path()).map_err(|_| invalid("no se pudo leer la carpeta"))?;
            if m.file_type().is_symlink() || is_reparse_point(&m) {
                return Err(invalid(format!("la extensión contiene un enlace: {name}")));
            }
            let child_rel = rel.join(name);
            if m.is_dir() {
                stack.push((entry.path(), child_rel, depth + 1));
            } else if m.is_file() {
                if m.len() > MAX_FILE_BYTES {
                    return Err(invalid(format!("archivo demasiado grande: {name}")));
                }
                bytes += m.len();
                files.push((child_rel, m.len()));
                if files.len() > MAX_FILES || bytes > MAX_TOTAL_BYTES {
                    return Err(invalid("la extensión es demasiado grande"));
                }
            } else {
                return Err(invalid(format!("entrada no permitida: {name}")));
            }
        }
    }
    Ok(SourceFolder {
        root: dir.to_path_buf(),
        files,
        bytes,
        manifest_bytes: Vec::new(),
        manifest_name: String::new(),
    })
}

#[cfg(windows)]
fn is_reparse_point(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_m: &std::fs::Metadata) -> bool {
    false
}

fn str_list(v: Option<&Value>, out: &mut Vec<String>, suffix: &str) {
    for p in v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).take(256) {
        let p: String = p.chars().filter(|c| !c.is_control()).take(512).collect();
        if !p.is_empty() {
            out.push(format!("{p}{suffix}"));
        }
    }
}

/// Parses `manifest.json` (a Chrome extension manifest, v2 or v3) into what the UI shows
/// before installing.
pub fn parse_manifest(path: &str, raw: &[u8], files: u32, bytes: u64) -> Result<ExtensionPreview, RpcError> {
    let text = std::str::from_utf8(raw).map_err(|_| invalid("manifest.json no es UTF-8"))?;
    // Chrome tolerates a UTF-8 BOM.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let m: Value = serde_json::from_str(text).map_err(|_| invalid("manifest.json no es JSON válido"))?;
    let o = m.as_object().ok_or_else(|| invalid("manifest.json debe ser un objeto"))?;
    let mv = o.get("manifest_version").and_then(Value::as_u64).ok_or_else(|| invalid("falta manifest_version"))?;
    if !(2..=3).contains(&mv) {
        return Err(invalid("manifest_version debe ser 2 o 3"));
    }
    let text_field = |k: &str, max: usize| -> Option<String> {
        o.get(k).and_then(Value::as_str).map(|s| s.chars().filter(|c| !c.is_control()).take(max).collect::<String>())
    };
    let name = text_field("name", 128).filter(|n| !n.trim().is_empty()).ok_or_else(|| invalid("falta el nombre"))?;
    let version = text_field("version", 64).filter(|v| !v.is_empty()).ok_or_else(|| invalid("falta la versión"))?;
    let mut permissions = Vec::new();
    str_list(o.get("permissions"), &mut permissions, "");
    str_list(o.get("optional_permissions"), &mut permissions, "?");
    let mut host_permissions = Vec::new();
    str_list(o.get("host_permissions"), &mut host_permissions, "");
    str_list(o.get("optional_host_permissions"), &mut host_permissions, "?");
    if mv == 2 {
        // MV2 mixes host patterns into `permissions`.
        let (hosts, apis): (Vec<String>, Vec<String>) =
            permissions.into_iter().partition(|p| p.contains("://") || p.starts_with("<all_urls>"));
        host_permissions.extend(hosts);
        permissions = apis;
    }
    for cs in o.get("content_scripts").and_then(Value::as_array).into_iter().flatten().take(64) {
        str_list(cs.get("matches"), &mut host_permissions, "");
    }
    host_permissions.sort();
    host_permissions.dedup();
    Ok(ExtensionPreview {
        path: path.to_owned(),
        name,
        version,
        description: text_field("description", 512).filter(|d| !d.is_empty()),
        manifest_version: mv as u32,
        permissions,
        host_permissions,
        files,
        bytes,
    })
}

/// Validates an unpacked extension folder chosen by the user and reads its manifest.
pub fn inspect_folder(path: &str) -> Result<(ExtensionPreview, SourceFolder), RpcError> {
    let p = sl_core::validate_local_path(path).map_err(|e| invalid(format!("ruta no válida: {e}")))?;
    let mut folder = scan_folder(&p)?;
    let manifest = p.join("manifest.json");
    let m = std::fs::symlink_metadata(&manifest).map_err(|_| invalid("la carpeta no tiene manifest.json"))?;
    if !m.is_file() || m.file_type().is_symlink() || is_reparse_point(&m) || m.len() > MAX_MANIFEST_BYTES {
        return Err(invalid("manifest.json no válido"));
    }
    let mut raw = Vec::new();
    std::fs::File::open(&manifest)
        .map_err(|_| invalid("no se pudo leer manifest.json"))?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|_| invalid("no se pudo leer manifest.json"))?;
    if raw.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(invalid("manifest.json no válido"));
    }
    let preview = parse_manifest(path, &raw, folder.files.len() as u32, folder.bytes)?;
    folder.manifest_bytes = raw;
    folder.manifest_name = preview.name.clone();
    Ok((preview, folder))
}

/// Directory of a profile's extensions under the root (`default` or the profile id).
pub fn profile_dir(root: &Path, profile_id: &str) -> Result<PathBuf, RpcError> {
    if !sl_core::is_valid_package_id(profile_id) {
        return Err(RpcError::new(codes::BAD_PARAMS, "perfil no válido"));
    }
    Ok(root.join(profile_id))
}

static NEXT: AtomicU32 = AtomicU32::new(0);

/// Copies a validated folder to `<root>\<profile>\<unique>` and returns the canonical
/// destination (checked to be strictly inside `root`). On any error nothing is left behind.
pub fn copy_into_root(src: &SourceFolder, root: &Path, profile_id: &str) -> Result<PathBuf, RpcError> {
    if src.files.len() > MAX_FILES {
        return Err(invalid("la extensión es demasiado grande"));
    }
    let root_meta = std::fs::symlink_metadata(&src.root).map_err(|_| invalid("la extensión cambió durante la copia"))?;
    if !root_meta.is_dir() || root_meta.file_type().is_symlink() || is_reparse_point(&root_meta) {
        return Err(invalid("la extensión cambió durante la copia"));
    }
    let canon_src_root =
        std::fs::canonicalize(&src.root).map_err(|_| invalid("la extensión cambió durante la copia"))?;

    let base = profile_dir(root, profile_id)?;
    std::fs::create_dir_all(&base).map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo crear la carpeta de extensiones"))?;
    let name = format!("ext-{}-{}", sl_core::now_ms(), NEXT.fetch_add(1, Ordering::Relaxed));
    let dest = base.join(name);
    let r = (|| -> Result<PathBuf, RpcError> {
        std::fs::create_dir(&dest).map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo crear la carpeta de la extensión"))?;
        let mut total_copied = 0u64;
        let mut manifest_verified = false;
        for (rel, _) in &src.files {
            // Walk every component from `src.root` to `rel` so an intermediate directory
            // swapped for a junction/symlink after `scan_folder` is caught before opening.
            let mut from = src.root.clone();
            let mut comps = rel.components().peekable();
            while let Some(c) = comps.next() {
                let Component::Normal(seg) = c else {
                    return Err(invalid("la extensión cambió durante la copia"));
                };
                let Some(seg_str) = seg.to_str() else {
                    return Err(invalid("la extensión cambió durante la copia"));
                };
                if !safe_name(seg_str) {
                    return Err(invalid("la extensión cambió durante la copia"));
                }
                from.push(seg);
                let m = std::fs::symlink_metadata(&from).map_err(|_| invalid("la extensión cambió durante la copia"))?;
                if m.file_type().is_symlink() || is_reparse_point(&m) {
                    return Err(invalid("la extensión cambió durante la copia"));
                }
                if comps.peek().is_some() && !m.is_dir() {
                    return Err(invalid("la extensión cambió durante la copia"));
                }
            }
            let canon_from =
                std::fs::canonicalize(&from).map_err(|_| invalid("la extensión cambió durante la copia"))?;
            if !canon_from.starts_with(&canon_src_root) {
                return Err(invalid("la extensión cambió durante la copia"));
            }
            let src_file = std::fs::File::open(&from).map_err(|_| invalid("la extensión cambió durante la copia"))?;
            let fmeta = src_file.metadata().map_err(|_| invalid("la extensión cambió durante la copia"))?;
            if !fmeta.is_file() || fmeta.len() > MAX_FILE_BYTES {
                return Err(invalid("la extensión cambió durante la copia"));
            }

            let to = dest.join(rel);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo copiar la extensión"))?;
            }
            let mut dst_file =
                std::fs::File::create(&to).map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo copiar la extensión"))?;
            if rel == Path::new("manifest.json") {
                let mut buf = Vec::new();
                src_file
                    .take(MAX_MANIFEST_BYTES + 1)
                    .read_to_end(&mut buf)
                    .map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo copiar la extensión"))?;
                if buf.len() as u64 > MAX_MANIFEST_BYTES {
                    return Err(invalid("manifest.json no válido"));
                }
                total_copied = total_copied.saturating_add(buf.len() as u64);
                if total_copied > MAX_TOTAL_BYTES {
                    return Err(invalid("la extensión es demasiado grande"));
                }
                if !src.manifest_bytes.is_empty() && buf != src.manifest_bytes {
                    return Err(invalid("el manifiesto de la extensión cambió durante la copia"));
                }
                let parsed = parse_manifest("", &buf, src.files.len() as u32, total_copied)?;
                if !src.manifest_name.is_empty() && parsed.name != src.manifest_name {
                    return Err(invalid("el manifiesto de la extensión cambió durante la copia"));
                }
                dst_file
                    .write_all(&buf)
                    .map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo copiar la extensión"))?;
                manifest_verified = true;
            } else {
                let mut limited = src_file.take(MAX_FILE_BYTES + 1);
                let copied = std::io::copy(&mut limited, &mut dst_file)
                    .map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo copiar la extensión"))?;
                if copied > MAX_FILE_BYTES {
                    return Err(invalid("la extensión cambió durante la copia"));
                }
                total_copied = total_copied.saturating_add(copied);
                if total_copied > MAX_TOTAL_BYTES {
                    return Err(invalid("la extensión es demasiado grande"));
                }
            }
        }
        if !manifest_verified {
            return Err(invalid("la carpeta no tiene manifest.json"));
        }
        let s = dest.to_str().ok_or_else(|| RpcError::new(codes::INTERNAL, "ruta no UTF-8"))?;
        sl_core::resolve_under_root(s, root).map_err(RpcError::from)
    })();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&dest);
    }
    r
}

/// Deletes an installed copy, only if it is strictly inside `root`.
pub fn remove_copy(path: &str, root: &Path) -> Result<(), RpcError> {
    let p = sl_core::resolve_under_root(path, root)?;
    std::fs::remove_dir_all(&p).map_err(|_| RpcError::new(codes::INTERNAL, "no se pudo borrar la copia de la extensión"))
}

/// Deletes every installed extension copy of a profile (profile deletion).
pub fn remove_profile_dir(root: &Path, profile_id: &str) -> Result<(), RpcError> {
    let dir = profile_dir(root, profile_id)?;
    if !dir.exists() {
        return Ok(());
    }
    let s = dir.to_str().ok_or_else(|| RpcError::new(codes::INTERNAL, "ruta no UTF-8"))?;
    let canon = sl_core::resolve_under_root(s, root)?;
    std::fs::remove_dir_all(canon).map_err(|_| RpcError::new(codes::INTERNAL, "no se pudieron borrar las extensiones del perfil"))
}

// ------------------------------------------------------------------ WebView2 profile data

/// Host setting (`sl.*`, UI cannot write it): WebView2 profile names whose data folder must
/// be deleted at the next start (before the browser process holds it open).
pub const PENDING_WIPE_KEY: &str = "sl.profiles.pendingWipe";

/// Folders a WebView2 profile may use inside `<udf>\EBWebView` (`WV2Profile_<name>`; the
/// runtime lowercases some names).
///
/// On Linux `udf` is `<data>/web` and a profile is the folder `<udf>/<name>` (WebKit
/// network session data + cache).
pub fn profile_data_dirs(udf: &Path, profile_name: &str) -> Vec<PathBuf> {
    if cfg!(not(windows)) {
        return vec![udf.join(profile_name)];
    }
    let base = udf.join("EBWebView");
    let mut v = vec![base.join(format!("WV2Profile_{profile_name}"))];
    let lower = base.join(format!("WV2Profile_{}", profile_name.to_ascii_lowercase()));
    if lower != v[0] {
        v.push(lower);
    }
    v
}

/// Deletes the data folders of the given WebView2 profile names (only `p-…` names produced by
/// `sl_engine::policy::profile_name`; never `Default` or the UI profile). Returns the names
/// that could not be removed (to retry next time).
pub fn wipe_profile_dirs(udf: &Path, names: &[String]) -> Vec<String> {
    let mut left = Vec::new();
    for n in names {
        if !n.starts_with("p-") || n.len() > 64 || !n.chars().all(|c| c.is_ascii_alphanumeric() || "-_~".contains(c)) {
            continue; // never touch anything we did not name
        }
        let mut ok = true;
        for d in profile_data_dirs(udf, n) {
            if d.exists() && std::fs::remove_dir_all(&d).is_err() {
                ok = false;
            }
        }
        if ok {
            tracing::info!(profile = %n, "datos de WebView2 del perfil borrados");
        } else {
            left.push(n.clone());
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sl-ext-{name}-{}-{}", std::process::id(), sl_core::now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_ext(dir: &Path, manifest: &str) {
        std::fs::create_dir_all(dir.join("js")).unwrap();
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        std::fs::write(dir.join("js").join("border.js"), "document.documentElement.style.outline='4px solid red'").unwrap();
    }

    const MV3: &str = r#"{"manifest_version":3,"name":"Borde","version":"1.0","description":"Pinta un borde",
        "permissions":["storage"],"optional_permissions":["tabs"],"host_permissions":["https://*/*"],
        "content_scripts":[{"matches":["<all_urls>"],"js":["js/border.js"]}]}"#;

    #[test]
    fn manifest_preview() {
        let p = parse_manifest("C:\\x", MV3.as_bytes(), 2, 10).unwrap();
        assert_eq!(p.name, "Borde");
        assert_eq!(p.manifest_version, 3);
        assert_eq!(p.permissions, vec!["storage", "tabs?"]);
        assert_eq!(p.host_permissions, vec!["<all_urls>", "https://*/*"]);
        let mv2 = r#"{"manifest_version":2,"name":"Old","version":"2","permissions":["cookies","https://a.example/*"]}"#;
        let p = parse_manifest("C:\\x", mv2.as_bytes(), 1, 1).unwrap();
        assert_eq!(p.permissions, vec!["cookies"]);
        assert_eq!(p.host_permissions, vec!["https://a.example/*"]);
        for bad in [
            "",
            "[]",
            "{}",
            r#"{"manifest_version":4,"name":"x","version":"1"}"#,
            r#"{"manifest_version":3,"name":"  ","version":"1"}"#,
            r#"{"manifest_version":3,"name":"x"}"#,
        ] {
            assert!(parse_manifest("C:\\x", bad.as_bytes(), 0, 0).is_err(), "{bad}");
        }
    }

    #[test]
    fn path_validation() {
        for bad in [
            "",
            "relative\\ext",
            "..\\ext",
            "C:\\a\\..\\b",
            "\\\\server\\share\\ext",
            "\\\\.\\pipe\\x",
            "C:\\ext:stream",
            "C:\\NUL\\x",
            "C:ext",
        ] {
            assert!(inspect_folder(bad).is_err(), "{bad:?} accepted");
        }
        let d = tmp("nomanifest");
        assert_eq!(inspect_folder(d.to_str().unwrap()).unwrap_err().code, "invalidExtension");
        std::fs::write(d.join("manifest.json"), "not json").unwrap();
        assert!(inspect_folder(d.to_str().unwrap()).is_err());
        let file = d.join("manifest.json");
        assert!(inspect_folder(file.to_str().unwrap()).is_err(), "a file is not a folder");
        std::fs::remove_dir_all(&d).unwrap();
        assert!(!safe_name("con.txt") && !safe_name("a.") && !safe_name("a:b") && safe_name("border.js"));
    }

    #[test]
    fn install_copy_stays_under_root_and_is_removed() {
        let src = tmp("src");
        write_ext(&src, MV3);
        let root = tmp("root");
        let (preview, folder) = inspect_folder(src.to_str().unwrap()).unwrap();
        assert_eq!(preview.files, 2);
        let dest = copy_into_root(&folder, &root, "default").unwrap();
        let canon_root = root.canonicalize().unwrap();
        let canon_root = PathBuf::from(canon_root.to_string_lossy().trim_start_matches(r"\\?\"));
        assert!(dest.starts_with(&canon_root), "{dest:?} under {canon_root:?}");
        assert!(dest.join("js").join("border.js").is_file());
        assert!(dest.join("manifest.json").is_file());
        // sl-core accepts the copy (add_in re-checks it is under the root) …
        let store = sl_core::Store::open_in_memory().unwrap();
        let ds = dest.to_str().unwrap();
        store.extensions().add_in(sl_core::DEFAULT_PROFILE_ID, "abcdefghijklmnopabcdefghijklmnop", "Borde", ds, &root).unwrap();
        // … and rejects the original folder, which is outside it.
        assert!(store.extensions().add_in(sl_core::DEFAULT_PROFILE_ID, "x", "B", src.to_str().unwrap(), &root).is_err());
        // Removing: never outside the root.
        assert!(remove_copy(src.to_str().unwrap(), &root).is_err());
        assert!(src.join("manifest.json").exists(), "the user's folder is never deleted");
        remove_copy(ds, &root).unwrap();
        assert!(!dest.exists());
        // Bad profile ids never become paths.
        assert!(copy_into_root(&folder, &root, "..").is_err());
        assert!(copy_into_root(&folder, &root, "a/b").is_err());
        std::fs::remove_dir_all(&src).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn links_inside_the_folder_are_refused() {
        let src = tmp("link");
        write_ext(&src, MV3);
        let target = tmp("link-target");
        // A junction needs no privilege on Windows.
        let link = src.join("evil");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J", link.to_str().unwrap(), target.to_str().unwrap()])
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            let e = inspect_folder(src.to_str().unwrap()).unwrap_err();
            assert!(e.message.contains("enlace"), "{}", e.message);
            std::fs::remove_dir(&link).unwrap();
        }
        std::fs::remove_dir_all(&src).unwrap();
        std::fs::remove_dir_all(&target).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn toctou_intermediate_junction_and_manifest_swap_are_refused() {
        let src = tmp("toctou");
        write_ext(&src, MV3);
        let root = tmp("toctou-root");
        let outside = tmp("toctou-outside");
        std::fs::write(outside.join("border.js"), "secret").unwrap();

        let (_, folder) = inspect_folder(src.to_str().unwrap()).unwrap();
        // Swap intermediate `js` folder with a junction after inspect_folder.
        std::fs::remove_dir_all(src.join("js")).unwrap();
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J", src.join("js").to_str().unwrap(), outside.to_str().unwrap()])
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            assert!(copy_into_root(&folder, &root, "default").is_err(), "intermediate junction must be rejected");
            std::fs::remove_dir(src.join("js")).unwrap();
        }
        // Restore clean dir and test manifest swap after inspect_folder.
        std::fs::create_dir_all(src.join("js")).unwrap();
        std::fs::write(src.join("js").join("border.js"), "ok").unwrap();
        let (_, folder2) = inspect_folder(src.to_str().unwrap()).unwrap();
        std::fs::write(
            src.join("manifest.json"),
            r#"{"manifest_version":3,"name":"Evil","version":"1.0"}"#,
        )
        .unwrap();
        assert!(copy_into_root(&folder2, &root, "default").is_err(), "manifest change during copy must be rejected");

        std::fs::remove_dir_all(&src).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn profile_wipe_only_touches_our_profiles() {
        let udf = tmp("udf");
        let mine = profile_data_dirs(&udf, "p-1234").remove(0);
        let default = profile_data_dirs(&udf, "Default").remove(0);
        let ui = profile_data_dirs(&udf, "starlight-ui").remove(0);
        for d in [&mine, &default, &ui] {
            std::fs::create_dir_all(d.join("Cookies")).unwrap();
        }
        let left = wipe_profile_dirs(&udf, &["p-1234".into(), "starlight-ui".into(), "Default".into(), "p-../x".into()]);
        assert!(left.is_empty());
        assert!(!mine.exists(), "the deleted profile's data folder is wiped");
        assert!(default.exists() && ui.exists(), "never other profiles");
        // The extensions copies of a profile go too, the root stays.
        let root = tmp("extroot");
        std::fs::create_dir_all(root.join("p1").join("ext-1")).unwrap();
        std::fs::create_dir_all(root.join("default").join("ext-2")).unwrap();
        remove_profile_dir(&root, "p1").unwrap();
        assert!(!root.join("p1").exists() && root.join("default").join("ext-2").exists());
        assert!(remove_profile_dir(&root, "..").is_err());
        std::fs::remove_dir_all(&udf).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }
}
