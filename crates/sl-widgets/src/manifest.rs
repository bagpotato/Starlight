//! Widget manifest (PLAN §8.2): typed view, permission parsing and the extra checks the widget
//! platform adds on top of [`sl_core::validate_widget_manifest`].

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::error::{Result, invalid};

/// Highest manifest `apiVersion` this crate understands.
pub const SUPPORTED_API_VERSION: u32 = 1;
/// Name of the manifest file at the package root.
pub const MANIFEST_FILE: &str = "manifest.json";
/// Maximum grid size a widget may declare on either axis.
pub const MAX_GRID_SPAN: u32 = 12;
/// Maximum serialized size of the manifest `settings` JSON Schema.
pub const MAX_SETTINGS_SCHEMA_BYTES: usize = 16 * 1024;
/// Top-level manifest keys the platform knows. Anything else is **ignored** (forward
/// compatibility) and reported by [`ParsedManifest::unknown_keys`] so the host can log a
/// warning. Must match `KNOWN_KEYS` in `@starlight/widget-sdk` (`src/manifest.ts`).
pub const KNOWN_MANIFEST_KEYS: &[&str] = &[
    "id",
    "name",
    "version",
    "apiVersion",
    "kind",
    "entry",
    "card",
    "icon",
    "description",
    "size",
    "permissions",
    "settings",
    "refresh",
    "$schema",
    "author",
    "homepage",
    "license",
];

/// Typed view of the manifest. Unknown keys are ignored (kept in [`ParsedManifest::raw`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WidgetManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    /// `"code"` (default, sandboxed iframe running `entry`) or `"declarative"` (shell renders `card`).
    #[serde(default)]
    pub kind: WidgetKind,
    /// ES module (or HTML page) of a code widget, relative to the package root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub entry: Option<String>,
    /// Declarative card JSON (see `@starlight/widget-sdk` `declarative` schema).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub card: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<SizeSpec>,
    #[serde(default)]
    pub permissions: Vec<String>,
    /// JSON Schema (`type: "object"`) the shell turns into the settings form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "Record<string, unknown>")]
    pub settings: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<RefreshSpec>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WidgetKind {
    #[default]
    Code,
    Declarative,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SizeSpec {
    /// `[w, h]` in grid cells.
    pub default: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub min_w: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub min_h: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_w: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_h: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RefreshSpec {
    pub min_interval_sec: u32,
}

/// `network:<pattern>` host pattern: exact host (`api.example.com`), or `*.example.com`
/// (any subdomain at any depth, **not** the apex), optionally with `:port` (default 443).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HostPattern {
    pub wildcard: bool,
    /// Lowercase host without the `*.` prefix.
    pub host: String,
    pub port: Option<u16>,
}

impl HostPattern {
    pub fn parse(p: &str) -> Option<Self> {
        if !sl_core::is_valid_host_pattern(p) {
            return None;
        }
        let (host, port) = match p.rsplit_once(':') {
            Some((h, port)) => (h, Some(port.parse().ok()?)),
            None => (p, None),
        };
        let (wildcard, host) = match host.strip_prefix("*.") {
            Some(h) => (true, h),
            None => (false, host),
        };
        Some(Self { wildcard, host: host.to_owned(), port })
    }

    /// `host` must already be normalized (lowercase ASCII / punycode, no trailing dot).
    pub fn matches(&self, host: &str, port: u16) -> bool {
        if port != self.port.unwrap_or(443) {
            return false;
        }
        if self.wildcard {
            host.len() > self.host.len() + 1
                && host.ends_with(self.host.as_str())
                && host.as_bytes()[host.len() - self.host.len() - 1] == b'.'
        } else {
            host == self.host
        }
    }
}

impl std::fmt::Display for HostPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.wildcard {
            f.write_str("*.")?;
        }
        f.write_str(&self.host)?;
        if let Some(p) = self.port {
            write!(f, ":{p}")?;
        }
        Ok(())
    }
}

/// A permission a widget can declare.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Permission {
    /// `storage`: `sl.storage.*` (per-instance key/value, quota-limited).
    Storage,
    /// `network:<pattern>`: `sl.net.fetch` to matching https hosts.
    Network(HostPattern),
    /// `history`: `sl.browser.history.*`.
    History,
    /// `downloads`: `sl.browser.downloads.*`.
    Downloads,
    /// `audio`: `sl.browser.audio.*` (list / control audible cards).
    Audio,
    /// `geolocation`: `sl.geo.current()`.
    Geolocation,
    /// `system`: `sl.system.metrics()` (CPU and memory telemetry).
    System,
}

impl Permission {
    pub fn parse(s: &str) -> Option<Self> {
        if let Some(host) = s.strip_prefix("network:") {
            return HostPattern::parse(host).map(Self::Network);
        }
        Some(match s {
            "storage" => Self::Storage,
            "history" => Self::History,
            "downloads" => Self::Downloads,
            "audio" => Self::Audio,
            "geolocation" => Self::Geolocation,
            "system" => Self::System,
            _ => return None,
        })
    }
}

impl std::fmt::Display for Permission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Storage => f.write_str("storage"),
            Self::Network(p) => write!(f, "network:{p}"),
            Self::History => f.write_str("history"),
            Self::Downloads => f.write_str("downloads"),
            Self::Audio => f.write_str("audio"),
            Self::Geolocation => f.write_str("geolocation"),
            Self::System => f.write_str("system"),
        }
    }
}

/// One declared permission; `optional` = declared with a trailing `?` (needs a runtime grant).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionSpec {
    pub permission: Permission,
    pub optional: bool,
}

/// A manifest that passed every check: sl-core's [`sl_core::validate_widget_manifest`] plus the
/// platform rules (known permissions, no duplicates, `apiVersion` supported, sane `size`,
/// `settings` schema object, `entry`/`card` present for the widget kind, safe file names).
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedManifest {
    pub raw: Value,
    pub manifest: WidgetManifest,
    pub permissions: Vec<PermissionSpec>,
}

impl ParsedManifest {
    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    /// File the code tier loads: `entry`, or `index.html` when absent. `None` for declarative widgets.
    pub fn entry(&self) -> Option<&str> {
        match self.manifest.kind {
            WidgetKind::Code => Some(self.manifest.entry.as_deref().unwrap_or("index.html")),
            WidgetKind::Declarative => None,
        }
    }

    /// Top-level keys of the manifest that are not in [`KNOWN_MANIFEST_KEYS`] (sorted). They
    /// are ignored; hosts should warn about them (a typo such as `permision` silently drops a
    /// declaration).
    pub fn unknown_keys(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .raw
            .as_object()
            .map(|o| o.keys().filter(|k| !KNOWN_MANIFEST_KEYS.contains(&k.as_str())).cloned().collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    /// Files that must exist in the package (entry / card / icon).
    pub fn required_files(&self) -> Vec<&str> {
        let mut v: Vec<&str> = Vec::new();
        v.extend(self.entry());
        v.extend(self.manifest.card.as_deref());
        v.extend(self.manifest.icon.as_deref());
        v
    }
}

/// Validates and parses a manifest JSON value.
pub fn parse_manifest(raw: &Value) -> Result<ParsedManifest> {
    sl_core::validate_widget_manifest(raw)?;
    let manifest: WidgetManifest =
        serde_json::from_value(raw.clone()).map_err(|e| invalid(format!("manifest: {e}")))?;
    if manifest.api_version > SUPPORTED_API_VERSION {
        return Err(invalid(format!(
            "manifest apiVersion {} is newer than supported ({SUPPORTED_API_VERSION})",
            manifest.api_version
        )));
    }
    if !is_safe_segment(&manifest.id) {
        return Err(invalid(format!("widget id `{}` is a reserved file name", manifest.id)));
    }
    for p in [&manifest.entry, &manifest.card, &manifest.icon].into_iter().flatten() {
        if !is_safe_package_path(p) {
            return Err(invalid(format!("unsafe path `{p}` in manifest")));
        }
    }
    match manifest.kind {
        WidgetKind::Code if manifest.card.is_some() => return Err(invalid("`card` is only valid for declarative widgets")),
        WidgetKind::Declarative if manifest.card.is_none() => return Err(invalid("declarative widgets need `card`")),
        WidgetKind::Declarative if manifest.entry.is_some() => {
            return Err(invalid("declarative widgets cannot have an `entry`"));
        }
        _ => {}
    }
    if let Some(e) = &manifest.entry
        && !(e.ends_with(".js") || e.ends_with(".mjs") || e.ends_with(".html"))
    {
        return Err(invalid("`entry` must be a .js, .mjs or .html file"));
    }
    if let Some(d) = &manifest.description
        && (d.chars().count() > 512 || d.chars().any(char::is_control))
    {
        return Err(invalid("`description` must be at most 512 characters without control characters"));
    }
    if let Some(s) = &manifest.size {
        let span = |v: u32| (1..=MAX_GRID_SPAN).contains(&v);
        let [w, h] = s.default;
        let (min_w, min_h) = (s.min_w.unwrap_or(1), s.min_h.unwrap_or(1));
        let (max_w, max_h) = (s.max_w.unwrap_or(MAX_GRID_SPAN), s.max_h.unwrap_or(MAX_GRID_SPAN));
        if ![w, h, min_w, min_h, max_w, max_h].into_iter().all(span)
            || !(min_w <= w && w <= max_w && min_h <= h && h <= max_h)
        {
            return Err(invalid(format!("`size` must satisfy 1 <= min <= default <= max <= {MAX_GRID_SPAN}")));
        }
    }
    if let Some(s) = &manifest.settings
        && (s.get("type").and_then(Value::as_str) != Some("object")
            || serde_json::to_string(s).map_or(usize::MAX, |j| j.len()) > MAX_SETTINGS_SCHEMA_BYTES)
    {
        return Err(invalid("`settings` must be a JSON Schema with `type: \"object\"` (max 16 KiB)"));
    }
    let mut permissions: Vec<PermissionSpec> = Vec::new();
    for s in &manifest.permissions {
        let (name, optional) = match s.strip_suffix('?') {
            Some(n) => (n, true),
            None => (s.as_str(), false),
        };
        let permission = Permission::parse(name).ok_or_else(|| invalid(format!("unknown permission `{name}`")))?;
        if permissions.iter().any(|p| p.permission == permission) {
            return Err(invalid(format!("duplicate permission `{name}`")));
        }
        permissions.push(PermissionSpec { permission, optional });
    }
    Ok(ParsedManifest { raw: raw.clone(), manifest, permissions })
}

const DOS_DEVICES: &[&str] = &["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"];

/// A single path segment that is safe as a file/directory name on every OS: the sl-core
/// charset (`[A-Za-z0-9._-]+`, not `.`/`..`), not a DOS device name (`con`, `com1.js`...) and
/// not ending in `.` (Windows strips it, aliasing another file).
pub fn is_safe_segment(seg: &str) -> bool {
    if !sl_core::is_valid_package_relative_path(seg) || seg.contains('/') || seg.ends_with('.') {
        return false;
    }
    let stem = seg.split('.').next().unwrap_or("").to_ascii_uppercase();
    if DOS_DEVICES.contains(&stem.as_str()) {
        return false;
    }
    let b = stem.as_bytes();
    !(b.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && (b'1'..=b'9').contains(&b[3]))
}

/// A relative, `/`-separated package path where every segment is [`is_safe_segment`]
/// (so no `..`, absolute paths, drive letters, backslashes, ADS `:` or device names), at most
/// 16 levels deep.
pub fn is_safe_package_path(p: &str) -> bool {
    sl_core::is_valid_package_relative_path(p) && p.split('/').count() <= 16 && p.split('/').all(is_safe_segment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({"id":"com.acme.weather","name":"Tiempo","version":"1.2.0","apiVersion":1,"entry":"dist/index.js",
            "icon":"icon.svg","size":{"default":[2,2],"minW":2,"minH":2,"maxW":4,"maxH":4},
            "permissions":["storage","network:api.open-meteo.com","geolocation?"],
            "settings":{"type":"object","properties":{"units":{"enum":["C","F"],"default":"C"}}},
            "refresh":{"minIntervalSec":300}})
    }

    #[test]
    fn plan_example_parses() {
        let m = parse_manifest(&base()).unwrap();
        assert_eq!(m.id(), "com.acme.weather");
        assert_eq!(m.permissions.len(), 3);
        assert!(m.permissions[2].optional);
        assert_eq!(m.permissions[2].permission, Permission::Geolocation);
        assert_eq!(m.required_files(), vec!["dist/index.js", "icon.svg"]);
        assert_eq!(Permission::parse("system"), Some(Permission::System));
        assert_eq!(Permission::System.to_string(), "system");
    }

    #[test]
    fn rejects_bad_manifests() {
        let patches = [
            ("permissions", json!(["camera"])),
            ("permissions", json!(["storage", "storage?"])),
            ("permissions", json!(["network:*"])),
            ("apiVersion", json!(2)),
            ("id", json!("con")),
            ("id", json!("LPT1.x")),
            ("entry", json!("dist/aux.js")),
            ("entry", json!("dist/index.css")),
            ("size", json!({"default":[5,2],"maxW":4})),
            ("size", json!({"default":[0,2]})),
            ("settings", json!({"type":"array"})),
            ("card", json!("card.json")),
            ("kind", json!("native")),
        ];
        for (k, v) in patches {
            let mut m = base();
            m[k] = v.clone();
            assert!(parse_manifest(&m).is_err(), "{k} = {v}");
        }
        let mut d = base();
        d["kind"] = json!("declarative");
        assert!(parse_manifest(&d).is_err(), "declarative with entry and no card");
        d.as_object_mut().unwrap().remove("entry");
        d["card"] = json!("card.json");
        assert!(parse_manifest(&d).is_ok());
    }

    #[test]
    fn unknown_keys_are_ignored_and_reported() {
        let mut m = base();
        m["permision"] = json!(["history"]);
        m["x-vendor"] = json!({"a": 1});
        m["author"] = json!("Acme");
        let p = parse_manifest(&m).expect("unknown keys never reject a manifest");
        assert_eq!(p.unknown_keys(), vec!["permision".to_owned(), "x-vendor".to_owned()]);
        assert_eq!(p.permissions.len(), 3, "the misspelt key declares nothing");
        assert!(parse_manifest(&base()).unwrap().unknown_keys().is_empty());
    }

    #[test]
    fn description_control_characters_are_rejected() {
        let mut m = base();
        m["description"] = json!("a\u{85}b");
        assert!(parse_manifest(&m).is_err(), "C1 controls count as control characters (same as TS)");
    }

    #[test]
    fn host_patterns() {
        let exact = HostPattern::parse("api.example.com").unwrap();
        assert!(exact.matches("api.example.com", 443));
        assert!(!exact.matches("api.example.com", 8443));
        assert!(!exact.matches("x.api.example.com", 443));
        let wild = HostPattern::parse("*.example.com").unwrap();
        assert!(wild.matches("a.example.com", 443) && wild.matches("a.b.example.com", 443));
        assert!(!wild.matches("example.com", 443), "apex is not matched by *.");
        assert!(!wild.matches("evilexample.com", 443));
        let port = HostPattern::parse("feeds.example.org:8443").unwrap();
        assert!(port.matches("feeds.example.org", 8443) && !port.matches("feeds.example.org", 443));
        assert_eq!(port.to_string(), "feeds.example.org:8443");
        assert!(HostPattern::parse("Example.com").is_none());
    }

    #[test]
    fn safe_paths() {
        for ok in ["index.html", "dist/index.js", "a/b/c.png", ".well-known/x"] {
            assert!(is_safe_package_path(ok), "{ok}");
        }
        for bad in ["", "/abs", "a//b", "../x", "a/../b", "a\\b", "C:/x", "a:b", "con", "x/NUL.txt", "com9.js", "a.", "a/b./c"] {
            assert!(!is_safe_package_path(bad), "{bad}");
        }
        assert!(!is_safe_package_path("a/".repeat(17).trim_end_matches('/')));
    }
}
