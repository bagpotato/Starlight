//! Typed `call.method` catalogue (docs/contracts.md §2).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::geometry::Rect;
use crate::messages::{codes, RpcError, UiLayer};
use crate::store::StoreMethod;
use crate::widgets::*;
use crate::browser::*;
use crate::import::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TileCreateParams {
    pub id: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub private: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NavAction {
    Back,
    Forward,
    Reload,
    Stop,
}

/// `{ url } | 'back' | 'forward' | 'reload' | 'stop'`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum Nav {
    Url { url: String },
    Action(NavAction),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileNavigateParams {
    pub id: String,
    pub nav: Nav,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileIdParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileSetMutedParams {
    pub id: String,
    pub muted: bool,
}

/// `tile.media {id, play}`: plays / pauses every `<audio>`/`<video>` of a page (the
/// title-bar music controller). The host runs a constant script: nothing is interpolated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileMediaParams {
    pub id: String,
    pub play: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TileSetZoomParams {
    pub id: String,
    pub factor: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TileFindParams {
    pub id: String,
    /// Empty string stops the current search.
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub forward: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub match_case: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FindResult {
    pub matches: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SnapshotResult {
    /// `starlight://snapshot/<id>/<n>.png`
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PermissionDecision {
    Allow,
    Deny,
    /// Let WebView2 apply its default behaviour (usually: ask with its own prompt).
    Default,
}

/// Contract addition (see docs/contract-changes.md): answer a `tile.permission` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TilePermissionResponseParams {
    pub id: String,
    #[ts(type = "number")]
    pub request_id: u64,
    pub state: PermissionDecision,
    /// Contract addition: remember `allow`/`deny` for this origin + kind (persisted in
    /// sl-core; future requests are answered without asking the UI). Ignored for
    /// private profiles and for `default`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub remember: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShellFocusUiParams {
    pub layer: UiLayer,
}

/// Contract addition: while `on`, `Esc` pressed inside a page is reserved (shell.keys).
/// With `id`, the next `frame` that moves that tile is animated by DirectComposition
/// (`IDCompositionAnimation`, ease-out cubic over `durationMs`, default 250, 0 = jump)
/// instead of jumping; the real `put_Bounds` is applied once when it ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ShellSetFocusModeParams {
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub duration_ms: Option<u32>,
}

/// Contract addition: extra shortcuts reserved for the UI (remapped shortcuts,
/// audit L9). Pressed inside a page they arrive as `shell.keys { combo }` with the
/// canonical name (`Ctrl+Shift+Alt+Key`). Letters/digits need Ctrl or Alt; F1..F24
/// may be alone; at most 32. Replaces the previous list; `[]` clears it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShellSetReservedKeysParams {
    pub combos: Vec<String>,
}

/// Contract addition: rects (CSS px, client area) of the UI's caption buttons.
/// `maximize` is reported to Windows as `HTMAXBUTTON` so hovering it opens the
/// Windows 11 Snap Layouts flyout; `null`/absent clears it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WindowCaptionButtonsParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub maximize: Option<Rect>,
}

/// `{}`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EmptyParams {}

/// A parsed, typed method call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum Method {
    #[serde(rename = "tile.create")]
    TileCreate(TileCreateParams),
    #[serde(rename = "tile.navigate")]
    TileNavigate(TileNavigateParams),
    #[serde(rename = "tile.destroy")]
    TileDestroy(TileIdParams),
    #[serde(rename = "tile.focus")]
    TileFocus(TileIdParams),
    #[serde(rename = "tile.setMuted")]
    TileSetMuted(TileSetMutedParams),
    #[serde(rename = "tile.media")]
    TileMedia(TileMediaParams),
    #[serde(rename = "tile.setZoom")]
    TileSetZoom(TileSetZoomParams),
    #[serde(rename = "tile.find")]
    TileFind(TileFindParams),
    #[serde(rename = "tile.print")]
    TilePrint(TileIdParams),
    #[serde(rename = "tile.devtools")]
    TileDevtools(TileIdParams),
    #[serde(rename = "tile.suspend")]
    TileSuspend(TileIdParams),
    #[serde(rename = "tile.resume")]
    TileResume(TileIdParams),
    #[serde(rename = "tile.snapshot")]
    TileSnapshot(TileIdParams),
    #[serde(rename = "tile.permissionResponse")]
    TilePermissionResponse(TilePermissionResponseParams),
    #[serde(rename = "shell.focusUi")]
    ShellFocusUi(ShellFocusUiParams),
    #[serde(rename = "shell.setReservedKeys")]
    ShellSetReservedKeys(ShellSetReservedKeysParams),
    #[serde(rename = "shell.setFocusMode")]
    ShellSetFocusMode(ShellSetFocusModeParams),
    #[serde(rename = "window.minimize")]
    WindowMinimize(EmptyParams),
    #[serde(rename = "window.maximize")]
    WindowMaximize(EmptyParams),
    #[serde(rename = "window.close")]
    WindowClose(EmptyParams),
    #[serde(rename = "window.startDrag")]
    WindowStartDrag(EmptyParams),
    #[serde(rename = "window.setCaptionButtons")]
    WindowSetCaptionButtons(WindowCaptionButtonsParams),
    #[serde(rename = "widget.open")]
    WidgetOpen(WidgetOpenParams),
    #[serde(rename = "widget.message")]
    WidgetMessage(WidgetMessageParams),
    #[serde(rename = "widget.update")]
    WidgetUpdate(WidgetUpdateParams),
    #[serde(rename = "widget.close")]
    WidgetClose(WidgetCardParams),
    #[serde(rename = "widget.permissionResponse")]
    WidgetPermissionResponse(WidgetPermissionResponseParams),
    #[serde(rename = "widgets.list")]
    WidgetsList(EmptyParams),
    #[serde(rename = "widgets.install")]
    WidgetsInstall(WidgetInstallParams),
    #[serde(rename = "widgets.setEnabled")]
    WidgetsSetEnabled(WidgetEnabledParams),
    #[serde(rename = "widgets.uninstall")]
    WidgetsUninstall(WidgetIdParams),
    #[serde(rename = "widgets.setGrant")]
    WidgetsSetGrant(WidgetGrantParams),
    #[serde(rename = "widgets.setDeveloperMode")]
    WidgetsSetDeveloperMode(WidgetDeveloperModeParams),
    #[serde(rename = "adblock.getState")]
    AdblockGetState(EmptyParams),
    #[serde(rename = "adblock.setEnabled")]
    AdblockSetEnabled(AdblockEnabledParams),
    #[serde(rename = "adblock.allowSite")]
    AdblockAllowSite(AdblockSiteParams),
    #[serde(rename = "adblock.disallowSite")]
    AdblockDisallowSite(AdblockSiteParams),
    #[serde(rename = "widgets.card")]
    WidgetsCard(WidgetIdParams),
    #[serde(rename = "extensions.list")]
    ExtensionsList(ExtensionsListParams),
    #[serde(rename = "extensions.inspect")]
    ExtensionsInspect(ExtensionInspectParams),
    #[serde(rename = "extensions.install")]
    ExtensionsInstall(ExtensionInstallParams),
    #[serde(rename = "extensions.setEnabled")]
    ExtensionsSetEnabled(BrowserExtensionEnabledParams),
    #[serde(rename = "extensions.remove")]
    ExtensionsRemove(BrowserExtensionIdParams),
    #[serde(rename = "profiles.delete")]
    ProfilesDelete(ProfileDeleteParams),
    #[serde(rename = "profiles.clearData")]
    ProfilesClearData(ClearBrowsingDataParams),
    #[serde(rename = "import.detectBrowsers")]
    ImportDetectBrowsers(EmptyParams),
    #[serde(rename = "import.run")]
    ImportRun(BrowserImportRunParams),
    #[serde(rename = "import.cancel")]
    ImportCancel(EmptyParams),
    /// `store.*` (see [`crate::store`]); serialized through [`StoreMethod`].
    #[serde(skip)]
    Store(StoreMethod),
}

/// Every method name the host understands (besides the `store.*` family).
pub const METHOD_NAMES: &[&str] = &[
    "tile.create",
    "tile.navigate",
    "tile.destroy",
    "tile.focus",
    "tile.setMuted",
    "tile.media",
    "tile.setZoom",
    "tile.find",
    "tile.print",
    "tile.devtools",
    "tile.suspend",
    "tile.resume",
    "tile.snapshot",
    "tile.permissionResponse",
    "shell.focusUi",
    "shell.setFocusMode",
    "shell.setReservedKeys",
    "window.minimize",
    "window.maximize",
    "window.close",
    "window.startDrag",
    "window.setCaptionButtons",
    "widget.open",
    "widget.message",
    "widget.update",
    "widget.close",
    "widget.permissionResponse",
    "widgets.list",
    "widgets.install",
    "widgets.setEnabled",
    "widgets.uninstall",
    "widgets.setGrant",
    "widgets.setDeveloperMode",
    "adblock.getState",
    "adblock.setEnabled",
    "adblock.allowSite",
    "adblock.disallowSite",
    "widgets.card",
    "extensions.list",
    "extensions.inspect",
    "extensions.install",
    "extensions.setEnabled",
    "extensions.remove",
    "profiles.delete",
    "profiles.clearData",
    "import.detectBrowsers",
    "import.run",
    "import.cancel",
];

/// Methods only the base layer may call: the widget runtime (the widget iframes and their
/// ports live in `base.html`). Everything else here is allowed from both layers.
pub const BASE_ONLY_METHODS: &[&str] =
    &["widget.open", "widget.message", "widget.update", "widget.close", "widget.permissionResponse"];

/// Methods only the overlay layer may call: browser import, which only Ajustes (rendered in
/// the overlay) starts. Its `import.progress` events go back to the overlay alone.
pub const OVERLAY_ONLY_METHODS: &[&str] = &["import.detectBrowsers", "import.run", "import.cancel"];

/// Whether `layer` may call the (non-`store.*`) method `name`. Unknown names (including
/// every `store.*` name, see [`crate::store::store_method_allowed`]) are refused.
pub fn method_allowed(layer: UiLayer, name: &str) -> bool {
    if !METHOD_NAMES.contains(&name) {
        return false;
    }
    match layer {
        UiLayer::Base => !OVERLAY_ONLY_METHODS.contains(&name),
        UiLayer::Overlay => !BASE_ONLY_METHODS.contains(&name),
    }
}

/// Whether `layer` may make the call `m`: `store.*` follows
/// [`crate::store::store_method_allowed`]; everything else [`method_allowed`], with the one
/// exception the overlay has for the widget runtime: gallery previews (`preview-*` card
/// ids, read-only sandboxed instances).
pub fn call_allowed(layer: UiLayer, m: &Method) -> bool {
    if let Method::Store(sm) = m {
        return crate::store::store_method_allowed(layer, sm.name());
    }
    if method_allowed(layer, m.name()) {
        return true;
    }
    match m {
        Method::WidgetOpen(p) => is_preview_card(&p.card_id),
        Method::WidgetMessage(p) => is_preview_card(&p.card_id),
        Method::WidgetUpdate(p) => is_preview_card(&p.card_id),
        Method::WidgetClose(p) => is_preview_card(&p.card_id),
        _ => false,
    }
}

impl Method {
    /// Parses `method` + `params` of a [`crate::Call`], distinguishing unknown methods from bad params.
    pub fn parse(method: &str, params: Value) -> Result<Self, RpcError> {
        if method.starts_with("store.") {
            return StoreMethod::parse(method, params).map(Self::Store);
        }
        if !METHOD_NAMES.contains(&method) {
            return Err(RpcError::new(codes::UNKNOWN_METHOD, format!("método desconocido: {method}")));
        }
        let params = if params.is_null() { Value::Object(Default::default()) } else { params };
        let envelope = serde_json::json!({ "method": method, "params": params });
        serde_json::from_value(envelope)
            .map_err(|e| RpcError::new(codes::BAD_PARAMS, format!("{method}: parámetros no válidos: {e}")))
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::TileCreate(_) => "tile.create",
            Self::TileNavigate(_) => "tile.navigate",
            Self::TileDestroy(_) => "tile.destroy",
            Self::TileFocus(_) => "tile.focus",
            Self::TileSetMuted(_) => "tile.setMuted",
            Self::TileMedia(_) => "tile.media",
            Self::TileSetZoom(_) => "tile.setZoom",
            Self::TileFind(_) => "tile.find",
            Self::TilePrint(_) => "tile.print",
            Self::TileDevtools(_) => "tile.devtools",
            Self::TileSuspend(_) => "tile.suspend",
            Self::TileResume(_) => "tile.resume",
            Self::TileSnapshot(_) => "tile.snapshot",
            Self::TilePermissionResponse(_) => "tile.permissionResponse",
            Self::ShellFocusUi(_) => "shell.focusUi",
            Self::ShellSetFocusMode(_) => "shell.setFocusMode",
            Self::ShellSetReservedKeys(_) => "shell.setReservedKeys",
            Self::WindowMinimize(_) => "window.minimize",
            Self::WindowMaximize(_) => "window.maximize",
            Self::WindowClose(_) => "window.close",
            Self::WindowStartDrag(_) => "window.startDrag",
            Self::WindowSetCaptionButtons(_) => "window.setCaptionButtons",
            Self::WidgetOpen(_) => "widget.open",
            Self::WidgetMessage(_) => "widget.message",
            Self::WidgetUpdate(_) => "widget.update",
            Self::WidgetClose(_) => "widget.close",
            Self::WidgetPermissionResponse(_) => "widget.permissionResponse",
            Self::WidgetsList(_) => "widgets.list",
            Self::WidgetsInstall(_) => "widgets.install",
            Self::WidgetsSetEnabled(_) => "widgets.setEnabled",
            Self::WidgetsUninstall(_) => "widgets.uninstall",
            Self::WidgetsSetGrant(_) => "widgets.setGrant",
            Self::WidgetsSetDeveloperMode(_) => "widgets.setDeveloperMode",
            Self::AdblockGetState(_) => "adblock.getState",
            Self::AdblockSetEnabled(_) => "adblock.setEnabled",
            Self::AdblockAllowSite(_) => "adblock.allowSite",
            Self::AdblockDisallowSite(_) => "adblock.disallowSite",
            Self::WidgetsCard(_) => "widgets.card",
            Self::ExtensionsList(_) => "extensions.list",
            Self::ExtensionsInspect(_) => "extensions.inspect",
            Self::ExtensionsInstall(_) => "extensions.install",
            Self::ExtensionsSetEnabled(_) => "extensions.setEnabled",
            Self::ExtensionsRemove(_) => "extensions.remove",
            Self::ProfilesDelete(_) => "profiles.delete",
            Self::ProfilesClearData(_) => "profiles.clearData",
            Self::ImportDetectBrowsers(_) => "import.detectBrowsers",
            Self::ImportRun(_) => "import.run",
            Self::ImportCancel(_) => "import.cancel",
            Self::Store(m) => m.name(),
        }
    }
}

/// Signature of one RPC method, for the typed TS client (`rpc.call<'tile.create'>()`).
#[derive(TS)]
#[ts(export)]
pub struct RpcSig<P: TS, R: TS> {
    pub params: P,
    pub result: R,
}

/// TypeScript-only map `method name -> { params, result }`.
#[derive(TS)]
#[ts(export)]
#[allow(dead_code)]
pub struct RpcMethods {
    #[ts(rename = "tile.create")]
    tile_create: RpcSig<TileCreateParams, ()>,
    #[ts(rename = "tile.navigate")]
    tile_navigate: RpcSig<TileNavigateParams, ()>,
    #[ts(rename = "tile.destroy")]
    tile_destroy: RpcSig<TileIdParams, ()>,
    #[ts(rename = "tile.focus")]
    tile_focus: RpcSig<TileIdParams, ()>,
    #[ts(rename = "tile.setMuted")]
    tile_set_muted: RpcSig<TileSetMutedParams, ()>,
    #[ts(rename = "tile.media")]
    tile_media: RpcSig<TileMediaParams, ()>,
    #[ts(rename = "tile.setZoom")]
    tile_set_zoom: RpcSig<TileSetZoomParams, ()>,
    #[ts(rename = "tile.find")]
    tile_find: RpcSig<TileFindParams, FindResult>,
    #[ts(rename = "tile.print")]
    tile_print: RpcSig<TileIdParams, ()>,
    #[ts(rename = "tile.devtools")]
    tile_devtools: RpcSig<TileIdParams, ()>,
    #[ts(rename = "tile.suspend")]
    tile_suspend: RpcSig<TileIdParams, ()>,
    #[ts(rename = "tile.resume")]
    tile_resume: RpcSig<TileIdParams, ()>,
    #[ts(rename = "tile.snapshot")]
    tile_snapshot: RpcSig<TileIdParams, SnapshotResult>,
    #[ts(rename = "tile.permissionResponse")]
    tile_permission_response: RpcSig<TilePermissionResponseParams, ()>,
    #[ts(rename = "shell.focusUi")]
    shell_focus_ui: RpcSig<ShellFocusUiParams, ()>,
    #[ts(rename = "shell.setReservedKeys")]
    shell_set_reserved_keys: RpcSig<ShellSetReservedKeysParams, ()>,
    #[ts(rename = "shell.setFocusMode")]
    shell_set_focus_mode: RpcSig<ShellSetFocusModeParams, ()>,
    #[ts(rename = "window.minimize")]
    window_minimize: RpcSig<EmptyParams, ()>,
    #[ts(rename = "window.maximize")]
    window_maximize: RpcSig<EmptyParams, ()>,
    #[ts(rename = "window.close")]
    window_close: RpcSig<EmptyParams, ()>,
    #[ts(rename = "window.startDrag")]
    window_start_drag: RpcSig<EmptyParams, ()>,
    #[ts(rename = "window.setCaptionButtons")]
    window_set_caption_buttons: RpcSig<WindowCaptionButtonsParams, ()>,
    /// Result: the `ready` host message to post to the widget's port.
    #[ts(rename = "widget.open")]
    widget_open: RpcSig<WidgetOpenParams, serde_json::Value>,
    /// Result: the host message to post to the widget's port, or `null`.
    #[ts(rename = "widget.message")]
    widget_message: RpcSig<WidgetMessageParams, Option<serde_json::Value>>,
    #[ts(rename = "widget.update")]
    widget_update: RpcSig<WidgetUpdateParams, ()>,
    #[ts(rename = "widget.close")]
    widget_close: RpcSig<WidgetCardParams, ()>,
    #[ts(rename = "widget.permissionResponse")]
    widget_permission_response: RpcSig<WidgetPermissionResponseParams, ()>,
    #[ts(rename = "widgets.list")]
    widgets_list: RpcSig<EmptyParams, WidgetsState>,
    /// `null` when the native picker was cancelled.
    #[ts(rename = "widgets.install")]
    widgets_install: RpcSig<WidgetInstallParams, Option<WidgetPackageInfo>>,
    #[ts(rename = "widgets.setEnabled")]
    widgets_set_enabled: RpcSig<WidgetEnabledParams, ()>,
    #[ts(rename = "widgets.uninstall")]
    widgets_uninstall: RpcSig<WidgetIdParams, ()>,
    #[ts(rename = "widgets.setGrant")]
    widgets_set_grant: RpcSig<WidgetGrantParams, ()>,
    #[ts(rename = "widgets.setDeveloperMode")]
    widgets_set_developer_mode: RpcSig<WidgetDeveloperModeParams, ()>,
    #[ts(rename = "adblock.getState")]
    adblock_get_state: RpcSig<EmptyParams, AdblockState>,
    #[ts(rename = "adblock.setEnabled")]
    adblock_set_enabled: RpcSig<AdblockEnabledParams, AdblockState>,
    #[ts(rename = "adblock.allowSite")]
    adblock_allow_site: RpcSig<AdblockSiteParams, AdblockState>,
    #[ts(rename = "adblock.disallowSite")]
    adblock_disallow_site: RpcSig<AdblockSiteParams, AdblockState>,
    /// The declarative card JSON of an installed `declarative` package (package images
    /// inlined as `data:` URLs). Validated by the UI before rendering.
    #[ts(rename = "widgets.card")]
    widgets_card: RpcSig<WidgetIdParams, serde_json::Value>,
    #[ts(rename = "extensions.list")]
    extensions_list: RpcSig<ExtensionsListParams, Vec<BrowserExtensionInfo>>,
    /// `null` when the native picker was cancelled.
    #[ts(rename = "extensions.inspect")]
    extensions_inspect: RpcSig<ExtensionInspectParams, Option<ExtensionPreview>>,
    #[ts(rename = "extensions.install")]
    extensions_install: RpcSig<ExtensionInstallParams, BrowserExtensionInfo>,
    #[ts(rename = "extensions.setEnabled")]
    extensions_set_enabled: RpcSig<BrowserExtensionEnabledParams, ()>,
    #[ts(rename = "extensions.remove")]
    extensions_remove: RpcSig<BrowserExtensionIdParams, ()>,
    #[ts(rename = "profiles.delete")]
    profiles_delete: RpcSig<ProfileDeleteParams, ()>,
    #[ts(rename = "profiles.clearData")]
    profiles_clear_data: RpcSig<ClearBrowsingDataParams, ()>,
    /// Chrome / Edge / Firefox profiles found under `%LOCALAPPDATA%` / `%APPDATA%`.
    #[ts(rename = "import.detectBrowsers")]
    import_detect_browsers: RpcSig<EmptyParams, Vec<BrowserProfile>>,
    /// Long-running: replies when the import ends (`import.progress` events meanwhile).
    #[ts(rename = "import.run")]
    import_run: RpcSig<BrowserImportRunParams, BrowserImportReport>,
    /// `true` if an import was running (its `import.run` then fails with `cancelled`).
    #[ts(rename = "import.cancel")]
    import_cancel: RpcSig<EmptyParams, bool>,
}
