//! Typed `store.*` methods (docs/contracts.md §2 + docs/contract-changes.md): the
//! IPC surface of `sl-core`. Every method's params are a camelCase object; a missing
//! `profileId` means [`sl_core::DEFAULT_PROFILE_ID`]. Errors carry
//! `sl_core::Error::code()` as `error.code` (see [`From<sl_core::Error>`] below).
//!
//! TypeScript: `StoreRpcMethods` (method name -> `{ params, result }`) is generated
//! into `bindings/` by the `export_store_bindings` test with `TS_RS_LARGE_INT=number`
//! (timestamps and versions are JS numbers).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sl_core::{
    ActivityHeatmap, BookmarkImport, BookmarkNode, Breakpoint, Card, Download, ExportBundle, Extension, HeatmapQuery,
    HistoryEntry, HistoryQuery, ImportOptions, ImportReport, Layout, LayoutItem, NewSpace, Permission,
    PermissionDecision as StoredDecision, Profile, SessionSnapshot, Settings, SiteActivity, Space, SpaceUpdate,
    WidgetPackage,
};
use ts_rs::TS;

use crate::messages::{RpcError, codes};
use crate::methods::{EmptyParams, RpcSig};

impl From<sl_core::Error> for RpcError {
    /// Validation errors keep their (user-facing) message; storage errors
    /// (`sqlite`, `io`, `json`, anything unknown) get a generic message and the
    /// details only go to the log, never to the UI.
    fn from(e: sl_core::Error) -> Self {
        let code = e.code();
        let message = match code {
            "notFound" | "invalidInput" | "invalidTransition" | "invalidImport" | "schemaTooNew" => e.to_string(),
            _ => {
                tracing::warn!(code, "error del almacén: {e}");
                "error interno del almacén".to_owned()
            }
        };
        RpcError::new(code, message)
    }
}

/// Least privilege per UI layer (audit S8). The base layer owns the data and may
/// call every `store.*` method. The overlay (palette, settings, panels, dialogs,
/// toasts) only gets reads plus the writes its panels perform; anything that
/// rewrites profiles, spaces, cards, layouts, packages, extensions, the session
/// or raw settings keys must go through the base layer.
pub fn store_method_allowed(layer: crate::messages::UiLayer, method: &str) -> bool {
    match layer {
        crate::messages::UiLayer::Base => STORE_METHOD_NAMES.contains(&method),
        crate::messages::UiLayer::Overlay => OVERLAY_STORE_METHODS.contains(&method),
    }
}

/// `store.*` methods the overlay may call (see [`store_method_allowed`]).
pub const OVERLAY_STORE_METHODS: &[&str] = &[
    // reads
    "store.profiles.list",
    "store.spaces.list",
    "store.spaces.get",
    "store.cards.list",
    "store.cards.get",
    "store.layouts.get",
    "store.layouts.all",
    "store.history.search",
    "store.history.heatmap",
    "store.history.siteActivity",
    "store.bookmarks.tree",
    "store.bookmarks.children",
    "store.bookmarks.search",
    "store.downloads.list",
    "store.permissions.list",
    "store.permissions.listOrigin",
    "store.widgetPackages.list",
    "store.widgetPackages.get",
    "store.widgetState.get",
    "store.widgetState.all",
    "store.extensions.list",
    "store.settings.get",
    "store.loadState",
    "store.getActivityHeatmap",
    "store.exportBundle",
    "store.transfer.export",
    // The overlay sends every mutation to the base layer as an intent over
    // `store.broadcast` (docs/contract-changes.md, Bloque E §1). Answering a live
    // permission prompt only resolves the request of the tile that asked.
    "store.broadcast",
    "store.respondPermission",
];

/// Resolves an optional `profileId`.
pub fn profile_or_default(p: &Option<String>) -> &str {
    p.as_deref().unwrap_or(sl_core::DEFAULT_PROFILE_ID)
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProfileParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct IdParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ProfileCreateParams {
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub private: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ProfileRenameParams {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SpaceCreateParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub space: NewSpace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SpaceUpdateParams {
    pub id: String,
    pub update: SpaceUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SpacesReorderParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SpaceIdParams {
    pub space_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CardInsertParams {
    pub space_id: String,
    pub card: Card,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct CardUpdateParams {
    pub card: Card,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CardMoveParams {
    pub id: String,
    pub space_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LayoutKeyParams {
    pub space_id: String,
    pub breakpoint: Breakpoint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LayoutSaveParams {
    pub space_id: String,
    pub breakpoint: Breakpoint,
    pub items: Vec<LayoutItem>,
}

/// Optimistic save: `expectedVersion` is the version the UI last read (0 = none).
/// Result: the new version, or `null` on a version conflict (re-read and merge).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LayoutSaveIfVersionParams {
    pub space_id: String,
    pub breakpoint: Breakpoint,
    pub items: Vec<LayoutItem>,
    pub expected_version: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistorySearchParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    #[serde(flatten)]
    pub query: HistoryQuery,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryHeatmapParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    #[serde(flatten)]
    pub query: HeatmapQuery,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRangeParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to: Option<i64>,
    /// Only for `siteActivity` (default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryUrlParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct HistoryIdParams {
    pub id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkParentParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    /// `null`/absent = root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkSearchParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkCreateParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent_id: Option<String>,
    pub title: String,
    /// Required for `createBookmark`, ignored by `createFolder`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub position: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct BookmarkUpdateParams {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkMoveParams {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub position: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkImportParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent_id: Option<String>,
    pub items: Vec<BookmarkImport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OriginParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub origin: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PermissionKeyParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub origin: String,
    /// `tile.permission.kind` (camelCase, e.g. `camera`).
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PermissionSetParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub origin: String,
    pub kind: String,
    pub decision: StoredDecision,
    /// Remembered decisions answer future `tile.permission` requests automatically
    /// (default `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub remembered: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WidgetInstallParams {
    #[ts(type = "unknown")]
    pub manifest: Value,
    pub installed_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct EnabledParams {
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WidgetInstanceParams {
    pub instance_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WidgetKeyParams {
    pub instance_id: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WidgetSetParams {
    pub instance_id: String,
    pub key: String,
    #[ts(type = "unknown")]
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionAddParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionEnabledParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionIdParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SettingsSetParams {
    pub settings: Settings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SettingsPatchParams {
    /// Partial `Settings` object merged over the current one.
    #[ts(type = "unknown")]
    pub patch: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SettingsKeyParams {
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SettingsKeyValueParams {
    pub key: String,
    #[ts(type = "unknown")]
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SessionSaveParams {
    pub snapshot: SessionSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TransferExportParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    /// Absent = every space of the profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub space_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TransferImportParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    pub bundle: ExportBundle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub options: Option<ImportOptions>,
}

// ---- compatibility with the names the UI's simulated backend uses (ui/src/ipc)

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SaveStateParams {
    #[ts(type = "unknown")]
    pub state: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ImportBundleParams {
    pub bundle: ExportBundle,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ActivityHeatmapParams {
    #[serde(default)]
    #[ts(optional)]
    pub tz_offset_minutes: Option<i32>,
}

/// `requestId` is the `tile.permission` request id (number or numeric string).
///
/// The field stays a [`Value`] for source compatibility, but deserialization only accepts
/// a non-negative integer or a string of ASCII digits that fits in `u64`, and normalizes
/// both to a JSON number: use [`RespondPermissionParams::request_id_u64`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RespondPermissionParams {
    #[ts(type = "string | number")]
    #[serde(deserialize_with = "de_request_id")]
    pub request_id: Value,
    pub origin: String,
    pub kind: String,
    pub allow: bool,
    #[serde(default)]
    pub remember: bool,
}

impl RespondPermissionParams {
    /// The request id as a number (always `Some` for deserialized params).
    pub fn request_id_u64(&self) -> Option<u64> {
        parse_request_id(&self.request_id)
    }
}

fn parse_request_id(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) if (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) => s.parse().ok(),
        _ => None,
    }
}

fn de_request_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    let v = Value::deserialize(d)?;
    parse_request_id(&v)
        .map(Value::from)
        .ok_or_else(|| serde::de::Error::custom("requestId debe ser un entero no negativo"))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct BroadcastParams {
    pub channel: String,
    #[ts(type = "unknown")]
    pub payload: Value,
}

macro_rules! store_methods {
    ($( $name:tt => $variant:ident($params:ty) -> $result:ty; )*) => {
        /// A parsed `store.*` call.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "method", content = "params")]
        pub enum StoreMethod {
            $( #[serde(rename = $name)] $variant($params), )*
        }

        /// Every `store.*` method name.
        pub const STORE_METHOD_NAMES: &[&str] = &[$($name),*];

        impl StoreMethod {
            pub fn name(&self) -> &'static str {
                match self { $( Self::$variant(_) => $name, )* }
            }
        }

        /// TypeScript-only map `store method name -> { params, result }`.
        #[derive(TS)]
        #[allow(dead_code, non_snake_case)]
        pub struct StoreRpcMethods {
            $( #[ts(rename = $name)] $variant: RpcSig<$params, $result>, )*
        }
    };
}

store_methods! {
    "store.profiles.list" => ProfilesList(EmptyParams) -> Vec<Profile>;
    "store.profiles.create" => ProfilesCreate(ProfileCreateParams) -> Profile;
    "store.profiles.rename" => ProfilesRename(ProfileRenameParams) -> ();
    "store.profiles.delete" => ProfilesDelete(IdParams) -> ();

    "store.spaces.list" => SpacesList(ProfileParams) -> Vec<Space>;
    "store.spaces.get" => SpacesGet(IdParams) -> Option<Space>;
    "store.spaces.create" => SpacesCreate(SpaceCreateParams) -> Space;
    "store.spaces.update" => SpacesUpdate(SpaceUpdateParams) -> Space;
    "store.spaces.reorder" => SpacesReorder(SpacesReorderParams) -> ();
    "store.spaces.delete" => SpacesDelete(IdParams) -> ();

    "store.cards.list" => CardsList(SpaceIdParams) -> Vec<Card>;
    "store.cards.get" => CardsGet(IdParams) -> Option<Card>;
    "store.cards.insert" => CardsInsert(CardInsertParams) -> ();
    "store.cards.update" => CardsUpdate(CardUpdateParams) -> ();
    "store.cards.moveToSpace" => CardsMoveToSpace(CardMoveParams) -> ();
    "store.cards.delete" => CardsDelete(IdParams) -> ();

    "store.layouts.get" => LayoutsGet(LayoutKeyParams) -> Option<Layout>;
    "store.layouts.all" => LayoutsAll(SpaceIdParams) -> BTreeMap<Breakpoint, Vec<LayoutItem>>;
    "store.layouts.save" => LayoutsSave(LayoutSaveParams) -> i64;
    "store.layouts.saveIfVersion" => LayoutsSaveIfVersion(LayoutSaveIfVersionParams) -> Option<i64>;
    "store.layouts.delete" => LayoutsDelete(LayoutKeyParams) -> ();

    "store.history.search" => HistorySearch(HistorySearchParams) -> Vec<HistoryEntry>;
    "store.history.heatmap" => HistoryHeatmap(HistoryHeatmapParams) -> ActivityHeatmap;
    "store.history.siteActivity" => HistorySiteActivity(HistoryRangeParams) -> Vec<SiteActivity>;
    "store.history.deleteRange" => HistoryDeleteRange(HistoryRangeParams) -> u32;
    "store.history.deleteUrl" => HistoryDeleteUrl(HistoryUrlParams) -> u32;
    "store.history.delete" => HistoryDelete(HistoryIdParams) -> ();

    "store.bookmarks.tree" => BookmarksTree(ProfileParams) -> Vec<BookmarkNode>;
    "store.bookmarks.children" => BookmarksChildren(BookmarkParentParams) -> Vec<BookmarkNode>;
    "store.bookmarks.search" => BookmarksSearch(BookmarkSearchParams) -> Vec<BookmarkNode>;
    "store.bookmarks.createFolder" => BookmarksCreateFolder(BookmarkCreateParams) -> BookmarkNode;
    "store.bookmarks.createBookmark" => BookmarksCreateBookmark(BookmarkCreateParams) -> BookmarkNode;
    "store.bookmarks.update" => BookmarksUpdate(BookmarkUpdateParams) -> ();
    "store.bookmarks.move" => BookmarksMove(BookmarkMoveParams) -> ();
    "store.bookmarks.delete" => BookmarksDelete(IdParams) -> ();
    "store.bookmarks.import" => BookmarksImport(BookmarkImportParams) -> u32;

    "store.downloads.list" => DownloadsList(ProfileParams) -> Vec<Download>;
    "store.downloads.remove" => DownloadsRemove(IdParams) -> ();
    "store.downloads.clearFinished" => DownloadsClearFinished(ProfileParams) -> u32;

    "store.permissions.list" => PermissionsList(ProfileParams) -> Vec<Permission>;
    "store.permissions.listOrigin" => PermissionsListOrigin(OriginParams) -> Vec<Permission>;
    "store.permissions.set" => PermissionsSet(PermissionSetParams) -> Permission;
    "store.permissions.remove" => PermissionsRemove(PermissionKeyParams) -> ();
    "store.permissions.clearOrigin" => PermissionsClearOrigin(OriginParams) -> u32;

    "store.widgetPackages.list" => WidgetPackagesList(EmptyParams) -> Vec<WidgetPackage>;
    "store.widgetPackages.get" => WidgetPackagesGet(IdParams) -> Option<WidgetPackage>;
    "store.widgetPackages.install" => WidgetPackagesInstall(WidgetInstallParams) -> WidgetPackage;
    "store.widgetPackages.setEnabled" => WidgetPackagesSetEnabled(EnabledParams) -> ();
    "store.widgetPackages.uninstall" => WidgetPackagesUninstall(IdParams) -> ();

    "store.widgetState.get" => WidgetStateGet(WidgetKeyParams) -> Option<Value>;
    "store.widgetState.set" => WidgetStateSet(WidgetSetParams) -> ();
    "store.widgetState.delete" => WidgetStateDelete(WidgetKeyParams) -> ();
    "store.widgetState.all" => WidgetStateAll(WidgetInstanceParams) -> BTreeMap<String, Value>;
    "store.widgetState.clear" => WidgetStateClear(WidgetInstanceParams) -> u32;

    "store.extensions.list" => ExtensionsList(ProfileParams) -> Vec<Extension>;
    "store.extensions.add" => ExtensionsAdd(ExtensionAddParams) -> ();
    "store.extensions.setEnabled" => ExtensionsSetEnabled(ExtensionEnabledParams) -> ();
    "store.extensions.remove" => ExtensionsRemove(ExtensionIdParams) -> ();

    "store.settings.get" => SettingsGet(EmptyParams) -> Settings;
    "store.settings.set" => SettingsSet(SettingsSetParams) -> ();
    "store.settings.update" => SettingsUpdate(SettingsPatchParams) -> Settings;
    "store.settings.getKey" => SettingsGetKey(SettingsKeyParams) -> Option<Value>;
    "store.settings.setKey" => SettingsSetKey(SettingsKeyValueParams) -> ();
    "store.settings.removeKey" => SettingsRemoveKey(SettingsKeyParams) -> ();

    "store.session.load" => SessionLoad(EmptyParams) -> Option<SessionSnapshot>;
    "store.session.save" => SessionSave(SessionSaveParams) -> i64;
    "store.session.clear" => SessionClear(EmptyParams) -> ();

    "store.transfer.export" => TransferExport(TransferExportParams) -> ExportBundle;
    "store.transfer.import" => TransferImport(TransferImportParams) -> ImportReport;

    "store.loadState" => LoadState(EmptyParams) -> Option<Value>;
    "store.saveState" => SaveState(SaveStateParams) -> ();
    "store.exportBundle" => ExportBundleCompat(EmptyParams) -> ExportBundle;
    "store.importBundle" => ImportBundleCompat(ImportBundleParams) -> ImportReport;
    "store.getActivityHeatmap" => GetActivityHeatmap(ActivityHeatmapParams) -> ActivityHeatmap;
    "store.respondPermission" => RespondPermission(RespondPermissionParams) -> ();
    "store.broadcast" => Broadcast(BroadcastParams) -> ();
}

impl StoreMethod {
    /// Parses a `store.*` call, distinguishing unknown methods from bad params.
    pub fn parse(method: &str, params: Value) -> Result<Self, RpcError> {
        if !STORE_METHOD_NAMES.contains(&method) {
            return Err(RpcError::new(codes::UNKNOWN_METHOD, format!("método desconocido: {method}")));
        }
        let params = if params.is_null() { Value::Object(Default::default()) } else { params };
        serde_json::from_value(serde_json::json!({ "method": method, "params": params }))
            .map_err(|e| RpcError::new(codes::BAD_PARAMS, format!("{method}: parámetros no válidos: {e}")))
    }
}

/// Key used by `store.loadState` / `store.saveState` (the UI's persisted blob).
pub const UI_STATE_KEY: &str = "ui.state";
