//! Wire protocol between a sandboxed widget (`@starlight/widget-sdk`) and the host, carried over
//! the `MessagePort` the host transfers at startup. TS bindings are generated into `bindings/`
//! (`cargo test -p sl-widgets`), including `WidgetRpcMethods` (method → `{ params, result }`).
//!
//! Handshake: the host creates a `MessageChannel`, and on the iframe's `load` event posts
//! `{type:"starlight:init", v:1}` with `port2` transferred to `iframe.contentWindow` (target
//! origin `"*"` is unavoidable for an opaque-origin sandbox; the message carries no data). The SDK
//! accepts it only if `event.source === window.parent` and exactly one port is attached; from
//! then on **everything** goes over the port: the SDK sends [`WidgetMessage::Hello`], the host
//! answers [`HostMessage::Ready`], then calls/results/events. The host binds the port to the
//! widget instance it created, so a widget can never claim another instance id.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Largest message (serialized JSON) accepted from a widget.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
pub const PROTOCOL_VERSION: u32 = 1;

/// Stable error codes (`error.code`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    /// Malformed message / params.
    BadParams,
    UnknownMethod,
    /// The manifest does not declare the permission (or the host is not allowed).
    PermissionDenied,
    /// Declared as optional (`?`) but not granted yet: call `permissions.request`.
    PermissionRequired,
    QuotaExceeded,
    RateLimited,
    /// `net.fetch` target refused by policy (scheme, host, private IP, redirect...).
    NetworkBlocked,
    NetworkError,
    TooLarge,
    Timeout,
    NotFound,
    /// The host does not implement this capability.
    Unsupported,
    /// Instance closed / unknown.
    NotReady,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RpcError {
    pub code: ErrorCode,
    pub message: String,
    /// For `permissionRequired` / `permissionDenied`: the permission string (e.g. `geolocation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub permission: Option<String>,
}

impl RpcError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), permission: None }
    }
    pub fn with_permission(mut self, p: impl Into<String>) -> Self {
        self.permission = Some(p.into());
        self
    }
    pub fn bad_params(m: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadParams, m)
    }
    pub fn blocked(m: impl Into<String>) -> Self {
        Self::new(ErrorCode::NetworkBlocked, m)
    }
    pub fn unsupported() -> Self {
        Self::new(ErrorCode::Unsupported, "not supported by this host")
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}
impl std::error::Error for RpcError {}

// ---------------------------------------------------------------- envelopes

/// Widget → host (over the port).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WidgetMessage {
    #[serde(rename_all = "camelCase")]
    Hello { sdk_version: String, protocol: u32 },
    Call {
        id: u32,
        method: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "unknown")]
        params: Option<Value>,
    },
}

/// Host → widget (over the port).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HostMessage {
    Ready(ReadyInfo),
    Result {
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "unknown")]
        value: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        error: Option<RpcError>,
    },
    Event(WidgetEvent),
}

impl HostMessage {
    pub fn ok(id: u32, value: Value) -> Self {
        Self::Result { id, value: Some(value), error: None }
    }
    pub fn err(id: u32, error: RpcError) -> Self {
        Self::Result { id, value: None, error: Some(error) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReadyInfo {
    pub protocol: u32,
    pub widget_id: String,
    pub instance_id: String,
    pub size: WidgetSize,
    pub theme: BTreeMap<String, String>,
    #[ts(type = "Record<string, unknown>")]
    pub settings: Value,
    pub permissions: Vec<PermissionState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WidgetSize {
    /// Grid cells.
    pub w: u32,
    pub h: u32,
    /// CSS pixels of the iframe.
    pub width_px: f64,
    pub height_px: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PermissionState {
    pub permission: String,
    pub optional: bool,
    pub granted: bool,
}

/// Events pushed by the host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "name", content = "data", rename_all = "camelCase")]
pub enum WidgetEvent {
    Resize(WidgetSize),
    Theme(BTreeMap<String, String>),
    Settings(#[ts(type = "Record<string, unknown>")] Value),
    Storage(StorageChange),
    Visibility { visible: bool },
    Permissions(Vec<PermissionState>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StorageChange {
    pub watch_id: u32,
    pub key: String,
    /// `null` when deleted.
    #[ts(type = "unknown")]
    pub value: Value,
}

// ---------------------------------------------------------------- params / results

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmptyParams {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageKeyParams {
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageSetParams {
    pub key: String,
    #[ts(type = "unknown")]
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageWatchParams {
    /// Keys to watch; absent = every key.
    #[serde(default)]
    #[ts(optional)]
    pub keys: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WatchResult {
    pub watch_id: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnwatchParams {
    pub watch_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "UPPERCASE")]
pub enum FetchMethod {
    Get,
    Head,
    Post,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BodyEncoding {
    Text,
    Base64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FetchParams {
    pub url: String,
    #[serde(default)]
    #[ts(optional)]
    pub method: Option<FetchMethod>,
    /// `[name, value]` pairs; only an allowlist is forwarded (see `net` module).
    #[serde(default)]
    #[ts(optional)]
    pub headers: Option<Vec<(String, String)>>,
    /// Text body (POST only).
    #[serde(default)]
    #[ts(optional)]
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FetchResult {
    pub status: u16,
    /// Final URL (after same-host redirects).
    pub url: String,
    /// Lowercase names; `set-cookie*` and proxy headers removed.
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub body_encoding: BodyEncoding,
    pub redirected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenUrlParams {
    pub url: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToastParams {
    pub message: String,
    #[serde(default)]
    #[ts(optional)]
    pub kind: Option<ToastKind>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistorySearchParams {
    #[serde(default)]
    #[ts(optional)]
    pub query: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub url: String,
    pub title: String,
    /// ms since epoch.
    pub visited_at: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LimitParams {
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub id: String,
    pub file_name: String,
    pub state: String,
    pub received_bytes: f64,
    #[ts(type = "number | null")]
    pub total_bytes: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AudioTile {
    pub tile_id: String,
    pub title: String,
    pub muted: bool,
    pub playing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AudioAction {
    Play,
    Pause,
    Mute,
    Unmute,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AudioControlParams {
    pub tile_id: String,
    pub action: AudioAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GeoPosition {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SystemMetrics {
    pub cpu_percent: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_percent: f64,
    pub cores: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PermissionParams {
    pub permission: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestResult {
    pub granted: bool,
}

/// Every method: `(name, params type, result type)`. Drives the generated `WidgetRpcMethods`.
pub const METHODS: &[(&str, &str, &str)] = &[
    ("storage.get", "StorageKeyParams", "unknown"),
    ("storage.set", "StorageSetParams", "null"),
    ("storage.delete", "StorageKeyParams", "null"),
    ("storage.keys", "EmptyParams", "Array<string>"),
    ("storage.watch", "StorageWatchParams", "WatchResult"),
    ("storage.unwatch", "UnwatchParams", "null"),
    ("net.fetch", "FetchParams", "FetchResult"),
    ("settings.get", "EmptyParams", "Record<string, unknown>"),
    ("theme.tokens", "EmptyParams", "Record<string, string>"),
    ("ui.openUrl", "OpenUrlParams", "null"),
    ("ui.toast", "ToastParams", "null"),
    ("browser.history.search", "HistorySearchParams", "Array<HistoryItem>"),
    ("browser.downloads.list", "LimitParams", "Array<DownloadItem>"),
    ("browser.audio.list", "EmptyParams", "Array<AudioTile>"),
    ("browser.audio.control", "AudioControlParams", "null"),
    ("geo.current", "EmptyParams", "GeoPosition"),
    ("system.metrics", "EmptyParams", "SystemMetrics"),
    ("permissions.query", "EmptyParams", "Array<PermissionState>"),
    ("permissions.request", "PermissionParams", "PermissionRequestResult"),
];

/// Contents of `bindings/WidgetRpcMethods.ts`.
pub fn methods_ts() -> String {
    let mut types: Vec<&str> = METHODS
        .iter()
        .flat_map(|(_, p, r)| [*p, *r])
        .filter(|t| t.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && !t.starts_with("Array") && !t.starts_with("Record"))
        .collect();
    for (_, _, r) in METHODS {
        if let Some(inner) = r.strip_prefix("Array<").and_then(|s| s.strip_suffix('>'))
            && inner.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        {
            types.push(inner);
        }
    }
    types.sort_unstable();
    types.dedup();
    let mut s = String::from("// Generated by sl-widgets (rpc::methods_ts). Do not edit.\n");
    for t in &types {
        s.push_str(&format!("import type {{ {t} }} from \"./{t}\";\n"));
    }
    s.push_str("\nexport type WidgetRpcMethods = {\n");
    for (m, p, r) in METHODS {
        s.push_str(&format!("  \"{m}\": {{ params: {p}; result: {r} }};\n"));
    }
    s.push_str("};\n\nexport type WidgetMethod = keyof WidgetRpcMethods;\n");
    s
}

/// Parses one raw message from a widget, enforcing [`MAX_MESSAGE_BYTES`].
pub fn parse_widget_message(raw: &str) -> Result<WidgetMessage, RpcError> {
    if raw.len() > MAX_MESSAGE_BYTES {
        return Err(RpcError::new(ErrorCode::TooLarge, "message too large"));
    }
    serde_json::from_str(raw).map_err(|e| RpcError::bad_params(format!("malformed message: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use ts_rs::{Config, TS};

    #[test]
    fn envelopes_roundtrip() {
        let m: WidgetMessage =
            serde_json::from_value(json!({"type":"call","id":3,"method":"storage.get","params":{"key":"a"}})).unwrap();
        assert!(matches!(m, WidgetMessage::Call { id: 3, .. }));
        let m: WidgetMessage = serde_json::from_value(json!({"type":"call","id":4,"method":"theme.tokens"})).unwrap();
        assert!(matches!(m, WidgetMessage::Call { params: None, .. }));
        let r = serde_json::to_value(HostMessage::err(1, RpcError::new(ErrorCode::QuotaExceeded, "x"))).unwrap();
        assert_eq!(r, json!({"type":"result","id":1,"error":{"code":"quotaExceeded","message":"x"}}));
        let e = serde_json::to_value(HostMessage::Event(WidgetEvent::Visibility { visible: true })).unwrap();
        assert_eq!(e, json!({"type":"event","name":"visibility","data":{"visible":true}}));
        assert!(parse_widget_message(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
    }

    /// Writes every TS binding into `crates/sl-widgets/bindings/`.
    #[test]
    fn export_bindings() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bindings");
        let cfg = Config::new().with_out_dir(&dir).with_large_int("number");
        macro_rules! export { ($($t:ty),* $(,)?) => { $( <$t as TS>::export_all(&cfg).unwrap(); )* } }
        export!(
            ErrorCode, RpcError, WidgetMessage, HostMessage, ReadyInfo, WidgetSize, PermissionState, WidgetEvent,
            StorageChange, EmptyParams, StorageKeyParams, StorageSetParams, StorageWatchParams, WatchResult,
            UnwatchParams, FetchMethod, BodyEncoding, FetchParams, FetchResult, OpenUrlParams, ToastKind, ToastParams,
            HistorySearchParams, HistoryItem, LimitParams, DownloadItem, AudioTile, AudioAction, AudioControlParams,
            GeoPosition, SystemMetrics, PermissionParams, PermissionRequestResult,
            crate::manifest::WidgetManifest, crate::manifest::WidgetKind, crate::manifest::SizeSpec,
            crate::manifest::RefreshSpec,
        );
        std::fs::write(dir.join("WidgetRpcMethods.ts"), methods_ts()).unwrap();
    }
}
