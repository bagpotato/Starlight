//! Events Rust -> UI (docs/contracts.md §3). Serialized as `{ name, payload }`
//! (wrapped by `HostToUi::Event` which adds `kind: 'event'`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileTitle {
    pub id: String,
    pub title: String,
}

/// Used by `tile.favicon` and `tile.url`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileUrl {
    pub id: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LoadState {
    Loading,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileLoadState {
    pub id: String,
    pub state: LoadState,
    /// 0..1 when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub progress: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileAudio {
    pub id: String,
    pub playing: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SecurityState {
    Secure,
    Insecure,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileSecurity {
    pub id: String,
    pub state: SecurityState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TileNavState {
    pub id: String,
    pub can_back: bool,
    pub can_forward: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TileNewWindow {
    pub opener_id: String,
    pub url: String,
    /// Contract addition: profile of the opener (`null` = default). The new card
    /// must be created in that profile / InPrivate mode, never in the active space's.
    #[serde(default)]
    pub profile_id: Option<String>,
    /// Contract addition: the opener is InPrivate.
    #[serde(default)]
    pub private: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BlockedReason {
    /// Scheme outside the allowlist (`file:`, `edge:`, `javascript:`, ...).
    Scheme,
    /// `window.open` without a user gesture, or over the rate limit.
    Popup,
    /// A link to an external protocol handler (`mailto:`, `ms-settings:`, ...).
    ExternalScheme,
}

/// Contract addition: the host blocked a navigation, popup or external protocol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileNavigationBlocked {
    pub id: String,
    pub url: String,
    pub reason: BlockedReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ContextMenuKind {
    Page,
    Link,
    Image,
    Selection,
    Audio,
    Video,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TileContextMenu {
    pub id: String,
    /// CSS px relative to the window client area.
    pub x: f64,
    pub y: f64,
    pub kind: ContextMenuKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub link_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub src_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub selection: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PermissionKind {
    Camera,
    Microphone,
    Geolocation,
    Notifications,
    OtherSensors,
    ClipboardRead,
    MultipleAutomaticDownloads,
    FileReadWrite,
    Autoplay,
    LocalFonts,
    MidiSystemExclusiveMessages,
    WindowManagement,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TilePermission {
    pub id: String,
    #[ts(type = "number")]
    pub request_id: u64,
    pub kind: PermissionKind,
    pub origin: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileFullscreen {
    pub id: String,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileCrashed {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileFocusChanged {
    /// `null` when no page has keyboard focus.
    pub id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DownloadState {
    InProgress,
    Completed,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DownloadProgress {
    /// Unique across runs (`dl-<startMs>-<n>`); also the sl-core download id.
    pub id: String,
    pub url: String,
    /// Destination path on disk.
    pub file: String,
    #[ts(type = "number")]
    pub received: u64,
    /// `null` when the server did not send a length.
    #[ts(type = "number | null")]
    pub total: Option<u64>,
    pub state: DownloadState,
    /// Contract addition: tile that started the download.
    #[serde(rename = "tileId", default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tile_id: Option<String>,
}

/// Contract addition: `store.broadcast` relays a UI message to both UI layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StoreBroadcast {
    pub channel: String,
    #[ts(type = "unknown")]
    pub payload: serde_json::Value,
}

/// Contract addition: tiles re-created by the host from the saved session at start.
/// `tile.create` for one of these ids adopts it (returns `null`, keeps its page).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionRestored {
    pub profile_id: Option<String>,
    pub active_space_id: Option<String>,
    pub tiles: Vec<RestoredTile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RestoredTile {
    pub id: String,
    pub space_id: String,
    pub url: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShellKeys {
    /// `Ctrl+K`, `Ctrl+E`, `Ctrl+T`, `Ctrl+W`, `Ctrl+1`..`Ctrl+9`, `Esc`.
    pub combo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "name", content = "payload")]
#[ts(export)]
pub enum Event {
    #[serde(rename = "tile.title")]
    TileTitle(TileTitle),
    #[serde(rename = "tile.favicon")]
    TileFavicon(TileUrl),
    #[serde(rename = "tile.url")]
    TileUrl(TileUrl),
    #[serde(rename = "tile.loadState")]
    TileLoadState(TileLoadState),
    #[serde(rename = "tile.audio")]
    TileAudio(TileAudio),
    #[serde(rename = "tile.security")]
    TileSecurity(TileSecurity),
    #[serde(rename = "tile.navState")]
    TileNavState(TileNavState),
    #[serde(rename = "tile.newWindow")]
    TileNewWindow(TileNewWindow),
    #[serde(rename = "tile.navigationBlocked")]
    TileNavigationBlocked(TileNavigationBlocked),
    #[serde(rename = "tile.contextMenu")]
    TileContextMenu(TileContextMenu),
    #[serde(rename = "tile.permission")]
    TilePermission(TilePermission),
    #[serde(rename = "tile.fullscreen")]
    TileFullscreen(TileFullscreen),
    #[serde(rename = "tile.crashed")]
    TileCrashed(TileCrashed),
    #[serde(rename = "tile.focusChanged")]
    TileFocusChanged(TileFocusChanged),
    #[serde(rename = "download.progress")]
    DownloadProgress(DownloadProgress),
    #[serde(rename = "shell.keys")]
    ShellKeys(ShellKeys),
    #[serde(rename = "store.broadcast")]
    StoreBroadcast(StoreBroadcast),
    #[serde(rename = "session.restored")]
    SessionRestored(SessionRestored),
    #[serde(rename = "tile.blockedCount")]
    TileBlockedCount(crate::widgets::TileBlockedCount),
    #[serde(rename = "widget.message")]
    WidgetMessage(crate::widgets::WidgetPortMessage),
    #[serde(rename = "widget.permission")]
    WidgetPermission(crate::widgets::WidgetPermissionPrompt),
    #[serde(rename = "widget.toast")]
    WidgetToast(crate::widgets::WidgetToast),
    #[serde(rename = "widget.openUrl")]
    WidgetOpenUrl(crate::widgets::WidgetOpenUrl),
    #[serde(rename = "widgets.changed")]
    WidgetsChanged(crate::widgets::WidgetsChanged),
    #[serde(rename = "shell.launch")]
    ShellLaunch(crate::widgets::ShellLaunch),
    #[serde(rename = "import.progress")]
    ImportProgress(crate::import::BrowserImportProgress),
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Self::TileTitle(_) => "tile.title",
            Self::TileFavicon(_) => "tile.favicon",
            Self::TileUrl(_) => "tile.url",
            Self::TileLoadState(_) => "tile.loadState",
            Self::TileAudio(_) => "tile.audio",
            Self::TileSecurity(_) => "tile.security",
            Self::TileNavState(_) => "tile.navState",
            Self::TileNewWindow(_) => "tile.newWindow",
            Self::TileNavigationBlocked(_) => "tile.navigationBlocked",
            Self::TileContextMenu(_) => "tile.contextMenu",
            Self::TilePermission(_) => "tile.permission",
            Self::TileFullscreen(_) => "tile.fullscreen",
            Self::TileCrashed(_) => "tile.crashed",
            Self::TileFocusChanged(_) => "tile.focusChanged",
            Self::DownloadProgress(_) => "download.progress",
            Self::ShellKeys(_) => "shell.keys",
            Self::StoreBroadcast(_) => "store.broadcast",
            Self::SessionRestored(_) => "session.restored",
            Self::TileBlockedCount(_) => "tile.blockedCount",
            Self::WidgetMessage(_) => "widget.message",
            Self::WidgetPermission(_) => "widget.permission",
            Self::WidgetToast(_) => "widget.toast",
            Self::WidgetOpenUrl(_) => "widget.openUrl",
            Self::WidgetsChanged(_) => "widgets.changed",
            Self::ShellLaunch(_) => "shell.launch",
            Self::ImportProgress(_) => "import.progress",
        }
    }
}
