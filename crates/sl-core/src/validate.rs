//! Input validation shared by the store: ids, filesystem paths, origins, URLs, colours and
//! widget manifests. Everything here is pure (no database access) and public so the host can
//! run the same checks before calling the store.

use std::path::{Component, Path, PathBuf, Prefix};

use serde_json::Value;

use crate::error::{Error, Result};

/// Maximum length of a package / extension id.
pub const MAX_ID_LEN: usize = 128;
/// Maximum length of a filesystem path handed to the store.
pub const MAX_PATH_LEN: usize = 1024;
/// Maximum serialized size of a widget manifest.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// Maximum number of permissions a widget manifest may request.
pub const MAX_MANIFEST_PERMISSIONS: usize = 32;

fn invalid(msg: impl Into<String>) -> Error {
    Error::InvalidInput(msg.into())
}

/// `^[a-zA-Z0-9._-]{1,128}$` that is also a safe Windows directory name: no leading or trailing
/// `.`, no `..` and not a DOS device name (`NUL`, `CON`, `COM1.x`...). Used for widget package
/// and extension ids (they become URL hosts — `starlight-widget://<id>/` — and directory names)
/// and profile ids. NTFS is case-insensitive: the store also refuses two packages / extensions
/// whose ids differ only in case.
pub fn is_valid_package_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains("..")
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !is_dos_device(id)
}

/// [`is_valid_package_id`] as a `Result`.
pub fn validate_package_id(id: &str) -> Result<()> {
    if is_valid_package_id(id) {
        Ok(())
    } else {
        Err(invalid(format!(
            "invalid id `{id}` (allowed: [A-Za-z0-9._-]{{1,128}}, no leading/trailing `.`, no `..`, no device names)"
        )))
    }
}

const DOS_DEVICES: &[&str] = &["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

fn is_dos_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if DOS_DEVICES.contains(&stem.as_str()) {
        return true;
    }
    let b = stem.as_bytes();
    b.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && b[3].is_ascii_digit() && b[3] != b'0'
}

/// Lexical validation of an absolute local path supplied by the UI/host:
/// rejects empty or over-long paths, NUL / control characters, relative and drive-relative
/// paths, `.` / `..` components, UNC and device paths (`\\host\share`, `\\.\pipe\x`), NTFS
/// alternate data streams (`file:stream`) and DOS device names (`NUL`, `COM1`...).
/// Verbatim drive paths (`\\?\C:\x`, what `canonicalize` returns on Windows) are accepted.
pub fn validate_local_path(path: &str) -> Result<PathBuf> {
    if path.is_empty() || path.len() > MAX_PATH_LEN {
        return Err(invalid("path must be 1..=1024 bytes"));
    }
    if path.chars().any(char::is_control) {
        return Err(invalid("path contains NUL or control characters"));
    }
    // `components()` silently drops `.` segments; reject them on the raw string.
    let body = path.strip_prefix(r"\\?\").unwrap_or(path);
    if body.split(['/', '\\']).any(|seg| seg == "." || seg == "..") {
        return Err(invalid(format!("`.` / `..` components are not allowed: `{path}`")));
    }
    let p = Path::new(path);
    let mut comps = p.components().peekable();
    if cfg!(windows) {
        match comps.next() {
            Some(Component::Prefix(pre)) => match pre.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
                _ => return Err(invalid(format!("UNC / device paths are not allowed: `{path}`"))),
            },
            _ => return Err(invalid(format!("path must be absolute: `{path}`"))),
        }
    }
    if !matches!(comps.next(), Some(Component::RootDir)) {
        return Err(invalid(format!("path must be absolute: `{path}`")));
    }
    // `//host/share` on non-Windows hosts is still suspicious; reject a doubled leading separator.
    if path.starts_with("//") || (path.starts_with(r"\\") && !path.starts_with(r"\\?\")) {
        return Err(invalid(format!("UNC / device paths are not allowed: `{path}`")));
    }
    for c in comps {
        match c {
            Component::Normal(name) => {
                let name = name.to_str().ok_or_else(|| invalid("path is not valid UTF-8"))?;
                if name.contains(':') {
                    return Err(invalid(format!("alternate data streams are not allowed: `{path}`")));
                }
                if cfg!(windows) && (is_dos_device(name) || name.ends_with(['.', ' '])) {
                    return Err(invalid(format!("reserved file name `{name}` in `{path}`")));
                }
            }
            _ => return Err(invalid(format!("`.` / `..` components are not allowed: `{path}`"))),
        }
    }
    Ok(p.to_path_buf())
}

/// Strips the `\\?\` verbatim prefix that `canonicalize` adds on Windows (`\\?\C:\x` → `C:\x`).
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\")
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return PathBuf::from(rest);
    }
    p
}

/// Validates `path` lexically ([`validate_local_path`]), canonicalizes it (resolving symlinks and
/// junctions; it must exist) and checks that it lies **strictly inside** `root` (also
/// canonicalized). Returns the canonical path. `root` is chosen by the host, never by the UI.
pub fn resolve_under_root(path: &str, root: &Path) -> Result<PathBuf> {
    validate_local_path(path)?;
    let canon_root = root.canonicalize().map_err(|e| invalid(format!("root `{}`: {e}", root.display())))?;
    let canon = Path::new(path).canonicalize().map_err(|e| invalid(format!("path `{path}`: {e}")))?;
    if canon == canon_root || !canon.starts_with(&canon_root) {
        return Err(invalid(format!("path `{path}` is outside the allowed directory")));
    }
    Ok(strip_verbatim(canon))
}

/// Whether `url` parses as an absolute `http:` / `https:` URL with a host, without
/// leading/trailing whitespace or control characters.
pub fn is_web_url(url: &str) -> bool {
    !url.is_empty()
        && url == url.trim()
        && !url.chars().any(char::is_control)
        && url::Url::parse(url)
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty()))
}

/// Normalizes a web origin with the WHATWG URL parser: lowercases scheme and host, drops
/// userinfo, path, query, fragment and default ports, punycodes IDNs.
/// `HTTPS://User@Example.COM:443/a` → `https://example.com`. Only `http`/`https` are accepted.
pub fn normalize_origin(origin: &str) -> Result<String> {
    let u = url::Url::parse(origin.trim()).map_err(|e| invalid(format!("invalid origin `{origin}`: {e}")))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(invalid(format!("origin `{origin}` must be http(s)")));
    }
    let o = u.origin();
    if !o.is_tuple() {
        return Err(invalid(format!("origin `{origin}` is opaque")));
    }
    Ok(o.ascii_serialization())
}

/// Permission kind: a camelCase identifier (`camera`, `clipboardRead`...), 1..=64 chars.
pub fn is_valid_permission_kind(kind: &str) -> bool {
    let mut b = kind.bytes();
    kind.len() <= 64 && b.next().is_some_and(|c| c.is_ascii_lowercase()) && b.all(|c| c.is_ascii_alphanumeric())
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
pub fn is_hex_color(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Network host pattern of a widget permission (`network:<pattern>`): an optional `*.` prefix,
/// then DNS labels (`[a-z0-9-]`, not starting/ending with `-`) and an optional `:port`.
/// No scheme, path, userinfo or bare wildcard.
pub fn is_valid_host_pattern(p: &str) -> bool {
    let (host, port) = match p.rsplit_once(':') {
        Some((h, port)) => (h, Some(port)),
        None => (p, None),
    };
    if let Some(port) = port
        && !port.parse::<u16>().is_ok_and(|n| n > 0)
    {
        return false;
    }
    let host = host.strip_prefix("*.").unwrap_or(host);
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// A path inside a widget package (`entry`, `icon`): relative, `/`-separated, each segment
/// `[A-Za-z0-9._-]+`, not `.` / `..`, not ending in `.` (Win32 strips it) and not a DOS device
/// name (`nul.js`, `COM1`). No backslashes, drive letters, `:` or leading `/`.
pub fn is_valid_package_relative_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 256
        && p.split('/').all(|seg| {
            !seg.is_empty()
                && !seg.ends_with('.')
                && seg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                && !is_dos_device(seg)
        })
}

fn manifest_str<'v>(m: &'v Value, key: &str, max: usize) -> Result<&'v str> {
    m.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control))
        .ok_or_else(|| invalid(format!("widget manifest needs a non-empty string `{key}` (max {max} chars)")))
}

/// Validates a widget manifest (PLAN §8.2): `id` ([`is_valid_package_id`]), `name`, `version`,
/// numeric `apiVersion >= 1`, optional `entry`/`icon` ([`is_valid_package_relative_path`]) and
/// optional `permissions` (identifiers or `network:<host pattern>`, each optionally ending in `?`).
pub fn validate_widget_manifest(m: &Value) -> Result<()> {
    if !m.is_object() {
        return Err(invalid("widget manifest must be an object"));
    }
    if serde_json::to_string(m)?.len() > MAX_MANIFEST_BYTES {
        return Err(invalid("widget manifest is too large"));
    }
    validate_package_id(manifest_str(m, "id", MAX_ID_LEN)?)?;
    manifest_str(m, "name", 128)?;
    let version = manifest_str(m, "version", 64)?;
    if !version.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')) {
        return Err(invalid(format!("invalid widget version `{version}`")));
    }
    if !m.get("apiVersion").and_then(Value::as_u64).is_some_and(|v| v >= 1) {
        return Err(invalid("widget manifest needs a numeric `apiVersion` >= 1"));
    }
    for key in ["entry", "icon"] {
        match m.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::String(p)) if is_valid_package_relative_path(p) => {}
            Some(_) => return Err(invalid(format!("widget manifest `{key}` must be a relative path inside the package"))),
        }
    }
    match m.get("permissions") {
        None | Some(Value::Null) => {}
        Some(Value::Array(perms)) => {
            if perms.len() > MAX_MANIFEST_PERMISSIONS {
                return Err(invalid("widget manifest requests too many permissions"));
            }
            for p in perms {
                let s = p.as_str().ok_or_else(|| invalid("widget permissions must be strings"))?;
                let s = s.strip_suffix('?').unwrap_or(s);
                let ok = match s.strip_prefix("network:") {
                    Some(host) => is_valid_host_pattern(host),
                    None => is_valid_permission_kind(s),
                };
                if !ok {
                    return Err(invalid(format!("invalid widget permission `{s}`")));
                }
            }
        }
        Some(_) => return Err(invalid("widget manifest `permissions` must be an array")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn package_ids() {
        for ok in ["com.acme.weather", "a", "A-b_c.9", &"x".repeat(128)] {
            assert!(is_valid_package_id(ok), "{ok}");
        }
        for bad in ["", ".", "..", "a/b", "a\\b", "../x", "a b", "a:b", "a\0b", "é", &"x".repeat(129)] {
            assert!(!is_valid_package_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn package_ids_and_paths_are_safe_ntfs_names() {
        for bad in ["com.acme.w.", ".hidden", "a..b", "NUL", "nul", "CON", "com1", "COM1.acme", "lpt9.x", "aux"] {
            assert!(!is_valid_package_id(bad), "{bad:?}");
        }
        for ok in ["com.acme.w", "com", "console", "com0", "starlight.builtin.rss", "a.nul"] {
            assert!(is_valid_package_id(ok), "{ok:?}");
        }
        for bad in ["dist/nul.js", "CON", "a/com1", "dist./x.js", "x.js.", "a/../b", "./a"] {
            assert!(!is_valid_package_relative_path(bad), "{bad:?}");
        }
        for ok in ["dist/index.js", "icon.svg", ".well-known/x", "a/b/c.png"] {
            assert!(is_valid_package_relative_path(ok), "{ok:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn local_path_table() {
        let ok = [r"C:\widgets\weather", "C:/widgets/weather", r"\\?\C:\widgets\w", r"D:\a.b\c-d"];
        for p in ok {
            assert!(validate_local_path(p).is_ok(), "{p}");
        }
        let bad = [
            "",
            "relative\\dir",
            "C:relative",
            r"\no-drive",
            r"C:\a\..\b",
            "C:/a/../../Windows",
            r"C:\a\.\b",
            r"\\server\share\x",
            "//server/share/x",
            r"\\?\UNC\server\share",
            r"\\.\pipe\evil",
            r"\\.\C:\x",
            "C:\\a\0b",
            r"C:\a\file.txt:stream",
            r"C:\a\NUL",
            r"C:\a\com1.txt",
            r"C:\a\trailing.",
        ];
        for p in bad {
            assert!(validate_local_path(p).is_err(), "{p:?}");
        }
        assert!(validate_local_path(&format!("C:\\{}", "a".repeat(1100))).is_err());
    }

    #[test]
    fn resolve_under_root_rejects_escape() {
        let base = std::env::temp_dir().join(format!("sl-core-root-{}", crate::util::new_id()));
        let root = base.join("root");
        let inside = root.join("pkg");
        let outside = base.join("outside");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let s = |p: &Path| p.to_str().unwrap().to_owned();
        let got = resolve_under_root(&s(&inside), &root).unwrap();
        assert!(got.ends_with("pkg"));
        assert!(!got.to_string_lossy().starts_with(r"\\?\"));
        assert!(resolve_under_root(&s(&outside), &root).is_err(), "outside root");
        assert!(resolve_under_root(&s(&root), &root).is_err(), "root itself");
        assert!(resolve_under_root(&s(&root.join("missing")), &root).is_err(), "must exist");
        assert!(resolve_under_root(&format!("{}/../outside", s(&inside)), &root).is_err(), "dotdot");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn origin_normalization_table() {
        let cases = [
            ("https://Example.COM", "https://example.com"),
            ("https://example.com:443/path?q#f", "https://example.com"),
            ("http://example.com:80", "http://example.com"),
            ("http://example.com:8080/", "http://example.com:8080"),
            ("https://accounts.google.com@evil.com/", "https://evil.com"),
            ("https://user:pw@x.org", "https://x.org"),
            ("HTTPS://BÜCHER.de", "https://xn--bcher-kva.de"),
            ("https://[::1]:443", "https://[::1]"),
            ("https://evil.com\\@good.com/", "https://evil.com"),
        ];
        for (input, want) in cases {
            assert_eq!(normalize_origin(input).unwrap(), want, "{input}");
        }
        for bad in ["", "example.com", "javascript:alert(1)", "file:///C:/x", "data:text/html,x", "edge://settings", "about:blank"] {
            assert!(normalize_origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn kinds_colours_urls_hosts() {
        assert!(is_valid_permission_kind("camera") && is_valid_permission_kind("clipboardRead"));
        for bad in ["", "Camera", "clip-board", "a b", "x'--", &"a".repeat(65)] {
            assert!(!is_valid_permission_kind(bad), "{bad}");
        }
        for ok in ["#fff", "#FFFA", "#2F66F5", "#2f66f5cc"] {
            assert!(is_hex_color(ok), "{ok}");
        }
        for bad in ["", "fff", "#ff", "#12345", "#gggggg", "red", "#fff;}body{", "url(x)"] {
            assert!(!is_hex_color(bad), "{bad}");
        }
        assert!(is_web_url("https://a.b/x") && is_web_url("http://localhost:3000"));
        for bad in [
            "javascript:alert(1)",
            "file:///C:/x",
            "data:text/html,1",
            "edge://settings",
            "about:blank",
            "x",
            "https://",
            " https://a.b/x",
            "https://a.b/x ",
            "https://a.b/\nx",
            "https://a.b/\rx",
            "https://a.b/\tx",
            "https://a.b/\0x",
        ] {
            assert!(!is_web_url(bad), "{bad:?}");
        }
        for ok in ["api.open-meteo.com", "*.example.com", "localhost:8080", "10.0.0.1"] {
            assert!(is_valid_host_pattern(ok), "{ok}");
        }
        for bad in ["", "*", "*.", "https://x.com", "x.com/path", "u@x.com", "-a.com", "a..b", "X.com", "x.com:0", "x.com:99999"] {
            assert!(!is_valid_host_pattern(bad), "{bad}");
        }
    }

    #[test]
    fn manifest_validation() {
        let good = json!({"id":"com.acme.w","name":"W","version":"1.2.0","apiVersion":1,"entry":"dist/index.js",
            "icon":"icon.svg","permissions":["storage","network:api.open-meteo.com","geolocation?"]});
        validate_widget_manifest(&good).unwrap();
        let patches = [
            ("id", json!("../evil")),
            ("id", json!("a/b")),
            ("id", json!("..")),
            ("name", json!("")),
            ("version", json!("1.0; rm")),
            ("apiVersion", json!(0)),
            ("apiVersion", json!("1")),
            ("entry", json!("../../x.js")),
            ("entry", json!("/abs.js")),
            ("entry", json!("C:\\x.js")),
            ("entry", json!("dist\\x.js")),
            ("icon", json!("a//b")),
            ("permissions", json!("storage")),
            ("permissions", json!([1])),
            ("permissions", json!(["network:*"])),
            ("permissions", json!(["network:https://x.com"])),
            ("permissions", json!(["Storage!"])),
        ];
        for (k, v) in patches {
            let mut m = good.clone();
            m[k] = v.clone();
            assert!(validate_widget_manifest(&m).is_err(), "{k} = {v}");
        }
        let mut many = good.clone();
        many["permissions"] = json!(vec!["storage"; 33]);
        assert!(validate_widget_manifest(&many).is_err());
    }
}
