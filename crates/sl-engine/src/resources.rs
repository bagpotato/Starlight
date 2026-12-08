//! `starlight://` scheme: `starlight://app/<path>` serves `ui/dist`, and
//! `starlight://snapshot/<id>/<n>.png` serves tile captures. Only the two UI
//! webviews register the filter, so remote pages cannot read these resources.
//!
//! Hardening (audit S2/S3):
//! * `ui/dist` is resolved only next to the executable (release) — never from the
//!   current directory or its ancestors. Debug builds also use the workspace's
//!   `ui/dist` and `STARLIGHT_UI_DIR`.
//! * [`safe_join`] decodes, rejects `..`, `:` (drives, NTFS alternate data
//!   streams), `\`, DOS device names and trailing dots/spaces, then canonicalizes
//!   and checks the result is still under the canonical root (symlinks/junctions).
//! * Every response carries `X-Content-Type-Options: nosniff`, `no-store`, and the
//!   app pages a strict Content-Security-Policy.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const APP_ORIGIN: &str = "starlight://app";
pub const DEV_ORIGIN: &str = "http://localhost:5173";

/// Max bytes served for one file of `ui/dist`.
const MAX_FILE: u64 = 64 * 1024 * 1024;

/// CSP of the real UI (`ui/dist`): scripts/styles/fonts only from the app
/// itself, no plugins, no remote frames, no form posts, not frameable. Images may
/// come from the app, host-served tile snapshots/favicons, `data:` and `blob:`;
/// nothing remote.
pub const APP_CSP: &str = "default-src 'none'; \
script-src 'self' starlight://app; \
style-src 'self' starlight://app 'unsafe-inline'; \
img-src 'self' starlight://app starlight://snapshot starlight://favicon data: blob:; \
font-src 'self' starlight://app data:; \
connect-src 'self' starlight://app; \
media-src 'self' starlight://app data: blob:; \
worker-src 'self' starlight://app blob:; \
frame-src 'self' starlight://app starlight-widget:; \
object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// CSP of the built-in fallback pages (static, inline script written by us).
pub const BUILTIN_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub struct Resources {
    ui_dir: Option<PathBuf>,
    snapshots: RefCell<HashMap<String, Vec<u8>>>,
}

pub struct Served {
    pub status: i32,
    pub mime: &'static str,
    pub body: Vec<u8>,
    /// Content-Security-Policy header (None for images / 404s).
    pub csp: Option<&'static str>,
    /// Content-Range header value (e.g. `bytes 0-1023/2048` for 206, or `bytes */2048` for 416).
    pub content_range: Option<String>,
    /// Whether to emit `Accept-Ranges: bytes`.
    pub accept_ranges: bool,
}

impl Served {
    /// Raw HTTP response headers for `CreateWebResourceResponse`.
    pub fn headers(&self) -> String {
        let mut h = format!(
            "Content-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff",
            self.mime,
            self.body.len()
        );
        if self.accept_ranges {
            h.push_str("\r\nAccept-Ranges: bytes");
        }
        if let Some(cr) = &self.content_range {
            h.push_str("\r\nContent-Range: ");
            h.push_str(cr);
        }
        h.push_str("\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin");
        if let Some(csp) = self.csp {
            h.push_str("\r\nContent-Security-Policy: ");
            h.push_str(csp);
        }
        h
    }
}

impl Resources {
    pub fn new(dev: bool) -> Self {
        let ui_dir = find_ui_dist(dev);
        match &ui_dir {
            Some(d) => tracing::info!("UI servida desde {}", d.display()),
            None => tracing::warn!("no se encontró ui/dist junto al ejecutable: se usará la página integrada"),
        }
        Self { ui_dir, snapshots: RefCell::new(HashMap::new()) }
    }

    pub fn has_ui_dist(&self) -> bool {
        self.ui_dir.is_some()
    }

    /// `key` = `<tileId>/<n>` (the tile id is validated by the engine).
    pub fn put_snapshot(&self, key: String, png: Vec<u8>) {
        self.put_image("snapshot", &key, png);
    }

    /// Favicon of a tile, `key` = `<tileId>/<n>`.
    pub fn put_favicon(&self, key: String, png: Vec<u8>) {
        self.put_image("favicon", &key, png);
    }

    fn put_image(&self, kind: &str, key: &str, png: Vec<u8>) {
        let mut map = self.snapshots.borrow_mut();
        // Keep memory bounded: drop older images of the same kind and tile.
        if let Some((tile, _)) = key.split_once('/') {
            let prefix = format!("{kind}/{tile}/");
            map.retain(|k, _| !k.starts_with(&prefix));
        }
        map.insert(format!("{kind}/{key}"), png);
    }

    /// Forgets every snapshot and favicon of a tile.
    pub fn drop_snapshots(&self, tile: &str) {
        let (a, b) = (format!("snapshot/{tile}/"), format!("favicon/{tile}/"));
        self.snapshots.borrow_mut().retain(|k, _| !k.starts_with(&a) && !k.starts_with(&b));
    }

    #[allow(dead_code)]
    pub fn serve(&self, uri: &str) -> Served {
        self.serve_with_range(uri, None)
    }

    pub fn serve_with_range(&self, uri: &str, range_header: Option<&str>) -> Served {
        let path = uri.split(['?', '#']).next().unwrap_or("");
        fn lower_prefix<'a>(p: &'a str, prefix: &str) -> Option<&'a str> {
            p.get(..prefix.len()).is_some_and(|h| h.eq_ignore_ascii_case(prefix)).then(|| &p[prefix.len()..])
        }
        for kind in ["snapshot", "favicon"] {
            let Some(rest) = lower_prefix(path, &format!("starlight://{kind}/")) else { continue };
            let key = rest.strip_suffix(".png").and_then(|k| {
                let (tile, n) = k.split_once('/')?;
                (sl_ipc::is_valid_tile_id(tile) && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(k)
            });
            return match key.and_then(|k| self.snapshots.borrow().get(&format!("{kind}/{k}")).cloned()) {
                Some(png) => Served {
                    status: 200,
                    mime: "image/png",
                    body: png,
                    csp: None,
                    content_range: None,
                    accept_ranges: false,
                },
                None => not_found(),
            };
        }
        let Some(rel) = lower_prefix(path, "starlight://app/") else {
            return not_found();
        };
        let rel = if rel.is_empty() { "base.html" } else { rel };
        if let Some(dir) = &self.ui_dir {
            return match safe_join(dir, rel).and_then(|f| read_capped(&f).map(|b| (f, b))) {
                Some((file, body)) => {
                    let mime = mime_for(&file);
                    let csp = mime.starts_with("text/html").then_some(APP_CSP);
                    serve_with_byte_range(body, mime, csp, range_header)
                }
                None => not_found(),
            };
        }
        let html = |s: &str| Served {
            status: 200,
            mime: "text/html; charset=utf-8",
            body: s.as_bytes().to_vec(),
            csp: Some(BUILTIN_CSP),
            content_range: None,
            accept_ranges: false,
        };
        match rel {
            "base.html" => html(BUILTIN_BASE),
            "overlay.html" => html(BUILTIN_OVERLAY),
            _ => not_found(),
        }
    }
}

/// Parses a single HTTP byte range (`bytes=start-end`, `bytes=start-`, or `bytes=-suffix`)
/// against a resource of `total` bytes. Returns inclusive `(start, end)` if satisfiable.
fn parse_byte_range(header: &str, total: usize) -> Option<(usize, usize)> {
    let trimmed = header.trim();
    let spec = trimmed
        .get(..6)
        .filter(|p| p.eq_ignore_ascii_case("bytes="))
        .map(|_| trimmed[6..].trim())?;
    if total == 0 || spec.is_empty() || spec.contains(',') {
        return None;
    }
    let (start_s, end_s) = spec.split_once('-')?;
    let (start_s, end_s) = (start_s.trim(), end_s.trim());
    if start_s.is_empty() {
        // Suffix range: bytes=-suffix
        let suffix: usize = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let len = suffix.min(total);
        Some((total - len, total - 1))
    } else if end_s.is_empty() {
        // Open-ended range: bytes=start-
        let start: usize = start_s.parse().ok()?;
        if start >= total {
            return None;
        }
        Some((start, total - 1))
    } else {
        // Closed range: bytes=start-end
        let start: usize = start_s.parse().ok()?;
        let end: usize = end_s.parse().ok()?;
        if start > end || start >= total {
            return None;
        }
        Some((start, end.min(total - 1)))
    }
}

fn serve_with_byte_range(body: Vec<u8>, mime: &'static str, csp: Option<&'static str>, range_header: Option<&str>) -> Served {
    let Some(raw) = range_header.map(str::trim).filter(|s| !s.is_empty()) else {
        return Served { status: 200, mime, body, csp, content_range: None, accept_ranges: true };
    };
    let total = body.len();
    match parse_byte_range(raw, total) {
        Some((start, end)) => Served {
            status: 206,
            mime,
            body: body[start..=end].to_vec(),
            csp,
            content_range: Some(format!("bytes {start}-{end}/{total}")),
            accept_ranges: true,
        },
        None => Served {
            status: 416,
            mime: "text/plain; charset=utf-8",
            body: Vec::new(),
            csp: Some("default-src 'none'"),
            content_range: Some(format!("bytes */{total}")),
            accept_ranges: true,
        },
    }
}

fn read_capped(p: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(p).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    std::fs::read(p).ok()
}

fn not_found() -> Served {
    Served {
        status: 404,
        mime: "text/plain; charset=utf-8",
        body: b"No encontrado".to_vec(),
        csp: Some("default-src 'none'"),
        content_range: None,
        accept_ranges: false,
    }
}

/// Percent-decodes a URL path; `None` on malformed escapes, NUL, or encoded
/// separators (`%2F`, `%5C`) that would change how the path is split.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            let v = u8::from_str_radix(hex, 16).ok()?;
            if matches!(v, 0 | b'/' | b'\\') {
                return None;
            }
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Windows reserved device names (any extension: `nul.txt` is still NUL).
fn is_dos_device(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$") {
        return true;
    }
    let Some(tail) = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")) else { return false };
    matches!(tail, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
}

/// One path segment that is safe on NTFS/Win32.
fn safe_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && !seg.ends_with('.')
        && !seg.ends_with(' ')
        && !seg.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\'))
        && !is_dos_device(seg)
}

/// Joins a URL path below `root` (already canonical) and returns the canonical
/// file path, or `None` if anything about it is suspicious or it escapes `root`.
pub fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let decoded = percent_decode(rel)?;
    if decoded.len() > 1024 || decoded.starts_with('/') {
        return None;
    }
    let segments: Vec<&str> = decoded.split('/').collect();
    if !segments.iter().all(|s| safe_segment(s)) {
        return None;
    }
    let mut p = root.to_path_buf();
    for s in segments {
        p.push(s);
    }
    let canon = std::fs::canonicalize(&p).ok()?;
    (canon.starts_with(root) && canon.is_file()).then_some(canon)
}

fn mime_for(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn usable(dir: &Path) -> Option<PathBuf> {
    let canon = std::fs::canonicalize(dir).ok()?;
    canon.join("base.html").is_file().then_some(canon)
}

/// Release: only `<exe dir>\ui\dist`. Debug builds (and `STARLIGHT_DEV=1`) also
/// accept `STARLIGHT_UI_DIR` and the workspace's `ui/dist`. Never the current
/// directory or arbitrary ancestors (a planted `C:\ui\dist` must not load into
/// the privileged `starlight://app` origin).
fn find_ui_dist(dev: bool) -> Option<PathBuf> {
    let trusted_dev = dev || cfg!(debug_assertions);
    if trusted_dev
        && let Some(d) = std::env::var_os("STARLIGHT_UI_DIR")
        && let Some(c) = usable(Path::new(&d))
    {
        return Some(c);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Some(c) = usable(&dir.join("ui").join("dist"))
    {
        return Some(c);
    }
    // Linux FHS install: `<prefix>/bin/starlight` + `<prefix>/share/starlight/ui`.
    #[cfg(target_os = "linux")]
    if let Ok(exe) = std::env::current_exe()
        && let Some(prefix) = exe.parent().and_then(Path::parent)
        && let Some(c) = usable(&prefix.join("share").join("starlight").join("ui"))
    {
        return Some(c);
    }
    if cfg!(debug_assertions) {
        let ws = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("ui").join("dist");
        return usable(&ws);
    }
    None
}

/// Fallback UI base: transparent (Mica shows through), a minimal title bar wired to
/// the contract (`window.*`), and a hint about how to get the real UI.
const BUILTIN_BASE: &str = r#"<!doctype html>
<html lang="es"><head><meta charset="utf-8"><title>Starlight</title>
<style>
  :root { color-scheme: light dark; font-family: "Segoe UI Variable", "Segoe UI", sans-serif; }
  html, body { margin: 0; height: 100%; background: transparent; color: #172033; overflow: hidden; }
  @media (prefers-color-scheme: dark) { body { color: #E6ECF8; } }
  header { height: 40px; display: flex; align-items: center; padding-left: 16px; gap: 8px; user-select: none; }
  header .title { flex: 1; font-size: 13px; opacity: .8; }
  header button { width: 46px; height: 40px; border: 0; background: transparent; color: inherit; font-size: 14px; }
  header button:hover { background: rgba(127,127,127,.18); }
  header button.close:hover { background: #c42b1c; color: white; }
  main { position: absolute; left: 24px; bottom: 16px; font-size: 12px; opacity: .7; max-width: 640px; }
  code { font-family: Consolas, monospace; }
</style></head>
<body>
<header id="bar"><span class="title">Starlight</span>
  <button data-m="window.minimize" title="Minimizar">&#x2013;</button>
  <button data-m="window.maximize" title="Maximizar">&#x25A1;</button>
  <button data-m="window.close" class="close" title="Cerrar">&#x2715;</button>
</header>
<main>Interfaz integrada de emergencia: <code>ui/dist</code> no está compilada.
Ejecuta <code>npm run build</code> en <code>ui/</code>, o arranca con <code>STARLIGHT_DEV=1</code> y <code>npm run dev</code>.</main>
<script>
  const wv = window.chrome && window.chrome.webview;
  let n = 1;
  const call = (method, params) => wv && wv.postMessage({ kind: 'call', id: n++, method, params: params || {} });
  document.querySelectorAll('button[data-m]').forEach(b => b.addEventListener('click', () => call(b.dataset.m)));
  document.getElementById('bar').addEventListener('mousedown', e => {
    if (e.button === 0 && e.target.tagName !== 'BUTTON') call('window.startDrag');
  });
  document.getElementById('bar').addEventListener('dblclick', e => { if (e.target.tagName !== 'BUTTON') call('window.maximize'); });
  if (wv) {
    wv.addEventListener('message', e => console.debug('[starlight]', e.data));
    wv.postMessage({ kind: 'ready', layer: 'base' });
  }
</script></body></html>"#;

const BUILTIN_OVERLAY: &str = r#"<!doctype html>
<html lang="es"><head><meta charset="utf-8"><title>Starlight overlay</title>
<style>html, body { margin: 0; height: 100%; background: transparent; }</style></head>
<body><script>
  const wv = window.chrome && window.chrome.webview;
  if (wv) {
    wv.postMessage({ kind: 'hitRegions', layer: 'overlay', rects: [] });
    wv.postMessage({ kind: 'ready', layer: 'overlay' });
  }
</script></body></html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    struct TempRoot(PathBuf);
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp_root(name: &str) -> TempRoot {
        let base = std::env::temp_dir().join(format!("sl-res-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("root").join("assets")).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        std::fs::write(base.join("root").join("base.html"), "<p>ok</p>").unwrap();
        std::fs::write(base.join("root").join("assets").join("a.js"), "1").unwrap();
        std::fs::write(base.join("outside").join("secret.txt"), "secret").unwrap();
        TempRoot(base)
    }

    #[test]
    fn safe_join_attacks() {
        let t = temp_root("join");
        let root = std::fs::canonicalize(t.0.join("root")).unwrap();
        assert_eq!(safe_join(&root, "base.html"), Some(root.join("base.html")));
        assert_eq!(safe_join(&root, "assets/a.js"), Some(root.join("assets").join("a.js")));
        assert_eq!(safe_join(&root, "assets%2Fa.js"), None, "encoded separator");
        for bad in [
            "../outside/secret.txt",
            "assets/../../outside/secret.txt",
            "%2e%2e/outside/secret.txt",
            "..%5Coutside%5Csecret.txt",
            "..\\outside\\secret.txt",
            "/base.html",
            "C:/Windows/win.ini",
            "C:base.html",
            "base.html:secret",
            "base.html::$DATA",
            "base.html.",
            "base.html ",
            "CON",
            "nul.txt",
            "aux.js",
            "assets/COM1.png",
            "lpt9",
            "CONIN$",
            "a%00b",
            "%zz",
            "assets//a.js",
            "./base.html",
            "missing.html",
            "assets",
        ] {
            assert_eq!(safe_join(&root, bad), None, "{bad:?}");
        }
    }

    #[test]
    fn safe_join_rejects_junction_escape() {
        let t = temp_root("junction");
        let root = std::fs::canonicalize(t.0.join("root")).unwrap();
        let link = t.0.join("root").join("evil");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(t.0.join("outside"))
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            eprintln!("mklink /J no disponible: se omite la prueba de junction");
            return;
        }
        assert!(link.join("secret.txt").is_file(), "junction works");
        assert_eq!(safe_join(&root, "evil/secret.txt"), None);
        let _ = std::fs::remove_dir(&link);
    }

    #[test]
    fn dos_devices() {
        for d in ["CON", "con", "PRN.txt", "AUX", "NUL", "nul.tar.gz", "COM1", "com9.js", "LPT1", "CONOUT$", "COM¹"] {
            assert!(is_dos_device(d), "{d}");
        }
        for ok in ["console.js", "com.js", "COM10", "lpt", "nullable.css", "base.html"] {
            assert!(!is_dos_device(ok), "{ok}");
        }
    }

    #[test]
    fn builtin_snapshots_and_headers() {
        let r = Resources { ui_dir: None, snapshots: RefCell::new(HashMap::new()) };
        let base = r.serve("starlight://app/base.html");
        assert_eq!(base.status, 200);
        let h = base.headers();
        assert!(h.contains("X-Content-Type-Options: nosniff"), "{h}");
        assert!(h.contains("Content-Security-Policy: default-src 'none'"), "{h}");
        assert_eq!(r.serve("starlight://app/overlay.html?x=1").status, 200);
        let nf = r.serve("starlight://app/nope.js");
        assert_eq!(nf.status, 404);
        assert!(nf.headers().contains("nosniff"));
        assert_eq!(r.serve("https://evil/").status, 404);
        r.put_snapshot("t1/1".into(), vec![1, 2]);
        r.put_snapshot("t1/2".into(), vec![3]);
        assert_eq!(r.serve("starlight://snapshot/t1/1.png").status, 404);
        let png = r.serve("starlight://snapshot/t1/2.png");
        assert_eq!(png.body, vec![3]);
        assert!(png.headers().contains("nosniff"));
        assert_eq!(r.serve("starlight://snapshot/t1/2").status, 404, ".png required");
        assert_eq!(r.serve("starlight://snapshot/t1/2.png.png").status, 404);
        assert_eq!(r.serve("starlight://snapshot/../t1/2.png").status, 404);
        r.put_favicon("t1/1".into(), vec![9]);
        assert_eq!(r.serve("starlight://favicon/t1/1.png").body, vec![9]);
        assert_eq!(r.serve("starlight://snapshot/t1/2.png").body, vec![3], "kinds are separate");
        r.drop_snapshots("t1");
        assert_eq!(r.serve("starlight://snapshot/t1/2.png").status, 404);
        assert_eq!(r.serve("starlight://favicon/t1/1.png").status, 404);
        assert!(!APP_CSP.contains("https:"), "no remote images");
        assert!(APP_CSP.contains("frame-src 'self' starlight://app starlight-widget:;"), "widget iframes");
    }

    #[test]
    fn app_pages_get_the_strict_csp() {
        let t = temp_root("csp");
        let root = std::fs::canonicalize(t.0.join("root")).unwrap();
        let r = Resources { ui_dir: Some(root), snapshots: RefCell::new(HashMap::new()) };
        let page = r.serve("starlight://app/");
        assert_eq!(page.status, 200);
        assert_eq!(page.csp, Some(APP_CSP));
        assert!(APP_CSP.contains("object-src 'none'") && APP_CSP.contains("frame-ancestors 'none'"));
        assert!(!APP_CSP.contains("unsafe-eval"));
        let js = r.serve("starlight://app/assets/a.js");
        assert_eq!(js.status, 200);
        assert!(js.headers().contains("nosniff"));
        assert_eq!(r.serve("starlight://app/../outside/secret.txt").status, 404);
        // With a ui/dist present, a missing file is 404 (no builtin fallback).
        assert_eq!(r.serve("starlight://app/overlay.html").status, 404);
    }

    #[test]
    fn video_mime_and_range_requests() {
        let t = temp_root("video");
        let root = std::fs::canonicalize(t.0.join("root")).unwrap();
        let data: Vec<u8> = (0u8..100).collect();
        std::fs::create_dir_all(root.join("star-vids")).unwrap();
        std::fs::write(root.join("star-vids").join("loop.mp4"), &data).unwrap();
        let r = Resources { ui_dir: Some(root), snapshots: RefCell::new(HashMap::new()) };

        // Full 200 response for .mp4
        let full = r.serve("starlight://app/star-vids/loop.mp4");
        assert_eq!(full.status, 200);
        assert_eq!(full.mime, "video/mp4");
        assert_eq!(full.body, data);
        let h = full.headers();
        assert!(h.contains("Content-Type: video/mp4"), "{h}");
        assert!(h.contains("Accept-Ranges: bytes"), "{h}");
        assert!(h.contains("Content-Length: 100"), "{h}");
        assert!(!h.contains("Content-Range:"), "{h}");

        // Closed range: bytes=start-end
        let r1 = r.serve_with_range("starlight://app/star-vids/loop.mp4", Some("bytes=10-19"));
        assert_eq!(r1.status, 206);
        assert_eq!(r1.mime, "video/mp4");
        assert_eq!(r1.body, &data[10..=19]);
        let h1 = r1.headers();
        assert!(h1.contains("Content-Range: bytes 10-19/100"), "{h1}");
        assert!(h1.contains("Content-Length: 10"), "{h1}");
        assert!(h1.contains("Accept-Ranges: bytes"), "{h1}");

        // Closed range clamping end beyond EOF
        let r2 = r.serve_with_range("starlight://app/star-vids/loop.mp4", Some("bytes=95-500"));
        assert_eq!(r2.status, 206);
        assert_eq!(r2.body, &data[95..100]);
        assert!(r2.headers().contains("Content-Range: bytes 95-99/100"));

        // Open-ended range: bytes=start-
        let r3 = r.serve_with_range("starlight://app/star-vids/loop.mp4", Some("bytes=90-"));
        assert_eq!(r3.status, 206);
        assert_eq!(r3.body, &data[90..100]);
        let h3 = r3.headers();
        assert!(h3.contains("Content-Range: bytes 90-99/100"), "{h3}");
        assert!(h3.contains("Content-Length: 10"), "{h3}");

        // Suffix range: bytes=-suffix
        let r4 = r.serve_with_range("starlight://app/star-vids/loop.mp4", Some("bytes=-8"));
        assert_eq!(r4.status, 206);
        assert_eq!(r4.body, &data[92..100]);
        let h4 = r4.headers();
        assert!(h4.contains("Content-Range: bytes 92-99/100"), "{h4}");
        assert!(h4.contains("Content-Length: 8"), "{h4}");

        // Suffix larger than total clamps to full body
        let r5 = r.serve_with_range("starlight://app/star-vids/loop.mp4", Some("bytes=-999"));
        assert_eq!(r5.status, 206);
        assert_eq!(r5.body, data);
        assert!(r5.headers().contains("Content-Range: bytes 0-99/100"));

        // Invalid / unsatisfiable ranges -> 416
        for bad in ["bytes=100-", "bytes=100-120", "bytes=50-20", "bytes=-0", "bytes=-", "bytes=abc", "items=0-5"] {
            let resp = r.serve_with_range("starlight://app/star-vids/loop.mp4", Some(bad));
            assert_eq!(resp.status, 416, "expected 416 for {bad:?}");
            assert!(resp.body.is_empty(), "empty body for {bad:?}");
            let hb = resp.headers();
            assert!(hb.contains("Content-Range: bytes */100"), "{bad:?}: {hb}");
            assert!(hb.contains("Content-Length: 0"), "{bad:?}: {hb}");
        }

        // Additional media MIME types
        assert_eq!(mime_for(Path::new("a.mp4")), "video/mp4");
        assert_eq!(mime_for(Path::new("a.m4v")), "video/mp4");
        assert_eq!(mime_for(Path::new("a.webm")), "video/webm");
        assert_eq!(mime_for(Path::new("a.mov")), "video/quicktime");
        assert_eq!(mime_for(Path::new("a.gif")), "image/gif");
        assert_eq!(mime_for(Path::new("a.avif")), "image/avif");
    }
}
