//! `starlight-widget://<id>/<path>` resolver. The shell registers the scheme (WebView2
//! `CoreWebView2CustomSchemeRegistration`: `HasAuthorityComponent = true`, `TreatAsSecure =
//! true`, no allowed origins) and forwards every `WebResourceRequested` for it here; the
//! returned [`WidgetResponse`] (status, headers, body) is turned into a `WebResourceResponse`
//! verbatim. Every response — errors included — carries the mandatory headers.
//!
//! The widget document is loaded in `<iframe sandbox="allow-scripts">` (opaque origin), so module
//! scripts are fetched in CORS mode with `Origin: null`; responses therefore send
//! `Access-Control-Allow-Origin: null`. That only lets sandboxed documents *read* package files,
//! which are public anyway; the scheme is not reachable from web content.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::manifest::{ParsedManifest, WidgetKind, is_safe_package_path};

pub const WIDGET_SCHEME: &str = "starlight-widget";
/// Mandatory CSP for everything served from `starlight-widget://`.
pub const WIDGET_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data:; connect-src 'none'; frame-ancestors starlight://app";
/// Largest file the resolver will serve.
pub const MAX_RESOURCE_BYTES: u64 = 8 * 1024 * 1024;

/// Path of the host-generated bootstrap document for `.js` entries.
const BOOTSTRAP_PATH: &str = "";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetResponse {
    pub status: u16,
    pub reason: &'static str,
    pub mime: &'static str,
    /// Includes `Content-Type`, `Content-Security-Policy`, `X-Content-Type-Options: nosniff`.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl WidgetResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// `"Name: value\r\n..."` as expected by `CreateWebResourceResponse`.
    pub fn headers_string(&self) -> String {
        self.headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect()
    }

    fn new(status: u16, reason: &'static str, mime: &'static str, body: Vec<u8>) -> Self {
        let headers = vec![
            ("Content-Type".to_owned(), mime.to_owned()),
            ("Content-Security-Policy".to_owned(), WIDGET_CSP.to_owned()),
            ("X-Content-Type-Options".to_owned(), "nosniff".to_owned()),
            ("Referrer-Policy".to_owned(), "no-referrer".to_owned()),
            ("Cache-Control".to_owned(), "no-cache".to_owned()),
            ("Access-Control-Allow-Origin".to_owned(), "null".to_owned()),
            ("Cross-Origin-Opener-Policy".to_owned(), "same-origin".to_owned()),
            ("Permissions-Policy".to_owned(), "camera=(), microphone=(), geolocation=(), usb=(), serial=(), hid=(), payment=()".to_owned()),
        ];
        Self { status, reason, mime, headers, body }
    }

    fn error(status: u16, reason: &'static str) -> Self {
        Self::new(status, reason, "text/plain; charset=utf-8", reason.as_bytes().to_vec())
    }
}

/// MIME by extension (allowlist; anything else is `application/octet-stream`, which `nosniff`
/// prevents from being executed as script or style).
pub fn mime_for(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

#[derive(Debug, Clone)]
struct Mounted {
    id: String,
    dir: PathBuf,
    entry: Option<String>,
}

/// Registry of installed, enabled widgets the resolver may serve.
#[derive(Debug, Default, Clone)]
pub struct WidgetResources {
    /// Keyed by lowercase id (Chromium may lowercase the authority of custom schemes).
    mounted: HashMap<String, Mounted>,
}

impl WidgetResources {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mounts an installed package directory (`InstalledPackage::path`). The directory is
    /// canonicalized once here; every request is re-checked against it. Fails if another id
    /// differing only in case is mounted.
    pub fn mount(&mut self, manifest: &ParsedManifest, dir: &Path) -> std::io::Result<()> {
        let dir = dir.canonicalize()?;
        let key = manifest.id().to_ascii_lowercase();
        if let Some(m) = self.mounted.get(&key)
            && m.id != manifest.id()
        {
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "widget id differs only in case"));
        }
        let entry = match manifest.manifest.kind {
            WidgetKind::Code => manifest.entry().map(str::to_owned),
            WidgetKind::Declarative => None,
        };
        self.mounted.insert(key, Mounted { id: manifest.id().to_owned(), dir, entry });
        Ok(())
    }

    pub fn unmount(&mut self, id: &str) {
        self.mounted.remove(&id.to_ascii_lowercase());
    }

    pub fn is_mounted(&self, id: &str) -> bool {
        self.mounted.contains_key(&id.to_ascii_lowercase())
    }

    /// Resolves one request. `GET`/`HEAD` only. `starlight-widget://<id>/` is the bootstrap
    /// document: for a `.js` entry a generated page that loads it as a classic deferred `<script>`
    /// (no inline script, so `script-src 'self'` holds); for an `.html` entry, that file.
    pub fn resolve(&self, method: &str, uri: &str) -> WidgetResponse {
        if !(method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD")) {
            return WidgetResponse::error(405, "Method Not Allowed");
        }
        let Some((id, path)) = parse_widget_uri(uri) else {
            return WidgetResponse::error(400, "Bad Request");
        };
        let Some(m) = self.mounted.get(&id.to_ascii_lowercase()) else {
            return WidgetResponse::error(404, "Not Found");
        };
        let mut resp = if path == BOOTSTRAP_PATH {
            match m.entry.as_deref() {
                Some(e) if e.ends_with(".html") => serve_file(&m.dir, e),
                Some(e) => WidgetResponse::new(200, "OK", "text/html; charset=utf-8", bootstrap_html(e).into_bytes()),
                None => WidgetResponse::error(404, "Not Found"),
            }
        } else {
            serve_file(&m.dir, &path)
        };
        if method.eq_ignore_ascii_case("HEAD") {
            resp.body.clear();
        }
        resp
    }
}

fn bootstrap_html(entry: &str) -> String {
    // `entry` passed is_safe_package_path ([A-Za-z0-9._-/]), so it needs no escaping.
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<style>html,body{{margin:0;height:100%;overflow:hidden;background:transparent}}</style></head>\
<body><div id=\"root\"></div><script defer src=\"/{entry}\"></script></body></html>\n"
    )
}

/// Splits `starlight-widget://<id>/<path>[?query][#frag]` into `(id, path)`. The path must be
/// empty (bootstrap) or [`is_safe_package_path`]; percent-escapes, backslashes, `..`, empty
/// segments, userinfo and ports are rejected rather than normalized.
pub fn parse_widget_uri(uri: &str) -> Option<(String, String)> {
    let rest = uri.get(..WIDGET_SCHEME.len() + 3)?;
    if !rest.eq_ignore_ascii_case(&format!("{WIDGET_SCHEME}://")) {
        return None;
    }
    let rest = &uri[WIDGET_SCHEME.len() + 3..];
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (id, path) = rest.split_once('/').unwrap_or((rest, ""));
    if !sl_core::is_valid_package_id(id) {
        return None;
    }
    if path.is_empty() {
        return Some((id.to_owned(), String::new()));
    }
    if !is_safe_package_path(path) {
        return None;
    }
    Some((id.to_owned(), path.to_owned()))
}

fn serve_file(dir: &Path, rel: &str) -> WidgetResponse {
    if !is_safe_package_path(rel) {
        return WidgetResponse::error(400, "Bad Request");
    }
    let mut p = dir.to_path_buf();
    for seg in rel.split('/') {
        p.push(seg);
    }
    // Defeat symlinks / junctions planted after install: the canonical file must stay inside.
    let Ok(canon) = p.canonicalize() else {
        return WidgetResponse::error(404, "Not Found");
    };
    if !canon.starts_with(dir) || canon == dir {
        return WidgetResponse::error(404, "Not Found");
    }
    let Ok(meta) = fs::metadata(&canon) else {
        return WidgetResponse::error(404, "Not Found");
    };
    if !meta.is_file() {
        return WidgetResponse::error(404, "Not Found");
    }
    if meta.len() > MAX_RESOURCE_BYTES {
        return WidgetResponse::error(413, "Payload Too Large");
    }
    let mut body = Vec::new();
    match fs::File::open(&canon).and_then(|f| f.take(MAX_RESOURCE_BYTES + 1).read_to_end(&mut body)) {
        Ok(n) if n as u64 <= MAX_RESOURCE_BYTES => WidgetResponse::new(200, "OK", mime_for(rel), body),
        Ok(_) => WidgetResponse::error(413, "Payload Too Large"),
        Err(_) => WidgetResponse::error(404, "Not Found"),
    }
}
