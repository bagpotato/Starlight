//! Widget platform and ad blocker over IPC (contract additions, see docs/contract-changes.md).
//!
//! Widget runtime (`widget.*`, base layer only): the base UI hosts every code widget in
//! `<iframe sandbox="allow-scripts" src="starlight-widget://<id>/">` and relays the frame's
//! `MessagePort` to the Rust broker, tagged with the **card id** (the instance id comes only
//! from that binding, never from the widget).
//!
//! 1. The widget's `hello` → `widget.open` → `ready` message (posted to the port by the UI).
//! 2. Every other port message → `widget.message` → the reply to post (or `null`).
//! 3. Asynchronous messages (storage watches, permission changes, answers to permission
//!    prompts) arrive as the `widget.message` event.
//!
//! Package management (`widgets.*`) and the ad blocker (`adblock.*`) may be called by both
//! layers (Settings and the gallery live in the overlay).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Size of a widget card (grid cells and CSS px).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetCardSize {
    pub w: u32,
    pub h: u32,
    pub width_px: f64,
    pub height_px: f64,
}

/// `widget.open`: binds a card to an instance of an installed widget. Returns the `ready`
/// host message to post to the widget's port.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetOpenParams {
    pub card_id: String,
    pub widget_id: String,
    pub size: WidgetCardSize,
    /// Theme tokens (`accent`, `bg`, `text-muted`…; the SDK writes them as `--sl-<name>`),
    /// exposed through `sl.theme.tokens()`.
    #[serde(default)]
    pub theme: BTreeMap<String, String>,
    /// The card's `instanceSettings` (`sl.settings`).
    #[serde(default)]
    #[ts(type = "Record<string, unknown>")]
    pub settings: Value,
    /// Profile of the card's space: `sl.browser.history/downloads` read that profile
    /// (absent = `"default"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    /// The card lives in a private space: browser data services return nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub private: Option<bool>,
}

/// `widget.message`: one raw message received on the card's port.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetMessageParams {
    pub card_id: String,
    #[ts(type = "unknown")]
    pub message: Value,
}

/// `widget.update`: new theme tokens and/or instance settings for an open instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetUpdateParams {
    pub card_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub theme: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "Record<string, unknown>")]
    pub settings: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetCardParams {
    pub card_id: String,
}

/// `widget.permissionResponse`: the user's answer to a `widget.permission` prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetPermissionResponseParams {
    pub card_id: String,
    #[ts(type = "number")]
    pub request_id: u64,
    pub granted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetInstallSource {
    /// A signed `.slw` archive.
    Slw,
    /// A package folder (unsigned only in developer mode).
    Folder,
}

/// `widgets.install`: without `path` the host shows the native file/folder picker (the reply
/// is `null` if the user cancels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetInstallParams {
    pub source: WidgetInstallSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WidgetIdParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WidgetEnabledParams {
    pub id: String,
    pub enabled: bool,
}

/// `widgets.setGrant`: grant / revoke an optional (`?`) permission of a package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WidgetGrantParams {
    pub id: String,
    pub permission: String,
    pub granted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WidgetDeveloperModeParams {
    pub on: bool,
}

/// One declared permission and whether it is active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WidgetPermissionInfo {
    pub permission: String,
    pub optional: bool,
    pub granted: bool,
}

/// An installed package as shown in the gallery and in Settings → Widgets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetPackageInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    /// `code` or `declarative`.
    pub kind: String,
    pub enabled: bool,
    /// `[w, h]` default size in grid cells.
    pub default_size: [u32; 2],
    pub min_size: [u32; 2],
    pub permissions: Vec<WidgetPermissionInfo>,
    /// Base64 ed25519 key pinned for upgrades; `null` = unsigned developer package.
    pub signer: Option<String>,
    #[ts(type = "number")]
    pub installed_at: i64,
    /// Unknown manifest keys that were ignored.
    pub ignored_keys: Vec<String>,
    /// The instance-settings defaults from the manifest's JSON Schema.
    #[ts(type = "Record<string, unknown>")]
    pub default_settings: Value,
}

/// `widgets.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetsState {
    pub developer_mode: bool,
    pub packages: Vec<WidgetPackageInfo>,
}

// ------------------------------------------------------------------ ad blocker

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AdblockEnabledParams {
    pub enabled: bool,
}

/// `adblock.allowSite` / `adblock.disallowSite`: a host or URL (normalized by the host).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AdblockSiteParams {
    pub site: String,
}

/// State of the ad blocker (`adblock.*` result). Persisted in sl-core settings as
/// `adblockEnabled` / `adblockAllowlist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AdblockState {
    pub enabled: bool,
    pub allowlist: Vec<String>,
    #[ts(type = "number")]
    pub session_total: u64,
}

// ------------------------------------------------------------------ events

/// `widget.message`: a host message to post to the card's port.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetPortMessage {
    pub card_id: String,
    #[ts(type = "unknown")]
    pub message: Value,
}

/// `widget.permission`: a widget asks for an optional permission (shown in the overlay's
/// permission dialog; answer with `widget.permissionResponse`). `requestId` never collides
/// with `tile.permission` ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetPermissionPrompt {
    pub card_id: String,
    #[ts(type = "number")]
    pub request_id: u64,
    pub widget_id: String,
    pub widget_name: String,
    pub permission: String,
}

/// `widget.toast` (`sl.ui.toast`, already validated and rate limited).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetToast {
    pub card_id: String,
    pub widget_id: String,
    pub message: String,
    /// `info` | `success` | `warning` | `error`.
    pub kind: String,
}

/// `widget.openUrl` (`sl.ui.openUrl`): an http(s) URL to open as a new card next to `cardId`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetOpenUrl {
    pub card_id: String,
    pub widget_id: String,
    pub url: String,
}

/// `widgets.changed`: installed packages, grants or developer mode changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WidgetsChanged {
    pub state: WidgetsState,
}

/// `tile.blockedCount`: requests blocked on the tile's current page (throttled; reset to 0
/// on every top-level navigation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileBlockedCount {
    pub id: String,
    #[ts(type = "number")]
    pub count: u64,
}

/// Request ids of `widget.permission` start here so they never collide with the engine's
/// `tile.permission` ids (both share the UI's permission queue). Below 2^53.
pub const WIDGET_PROMPT_ID_BASE: u64 = 1 << 40;

/// `shell.launch` (base only): a URL / command forwarded from the command line or another
/// instance (`system_integration`). The UI opens it with the normal `tile.create` path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum ShellLaunch {
    OpenUrl { url: String },
    NewCard,
    PrivateSpace,
}
