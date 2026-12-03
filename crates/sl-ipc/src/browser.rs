//! Browser-level management over IPC (contract additions, see docs/contract-changes.md):
//! unpacked browser extensions per profile (`extensions.*`), profile deletion and
//! "clear browsing data" (`profiles.*`).
//!
//! There is no Chrome Web Store in WebView2: only **unpacked** extension folders can be
//! loaded. The host copies the chosen folder under `%LOCALAPPDATA%\Starlight\extensions`
//! (path validated, size limited, no links) and adds the copy with
//! `ICoreWebView2Profile7::AddBrowserExtension`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// An extension loaded in a WebView2 profile (`extensions.list` / `extensions.install`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserExtensionInfo {
    /// WebView2's extension id (32 letters `a`..`p`).
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Folder of the installed copy (under the host's extensions directory), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
}

/// `extensions.list {profileId?}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExtensionsListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
}

/// `extensions.inspect {path?}`: reads `manifest.json` of an unpacked extension folder so the
/// UI can show its name and permissions **before** installing. Without `path` the host shows
/// the native folder picker (`null` if cancelled).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExtensionInspectParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
}

/// What an unpacked extension declares (`extensions.inspect` result).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExtensionPreview {
    /// The (validated) folder to pass to `extensions.install`.
    pub path: String,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    pub manifest_version: u32,
    /// `permissions` (+ `optional_permissions`, marked with a trailing `?`).
    pub permissions: Vec<String>,
    /// `host_permissions` (MV3) and content-script `matches`.
    pub host_permissions: Vec<String>,
    /// Number of files that will be copied.
    pub files: u32,
    #[ts(type = "number")]
    pub bytes: u64,
}

/// `extensions.install {path, profileId?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExtensionInstallParams {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
}

/// `extensions.setEnabled {id, enabled, profileId?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserExtensionEnabledParams {
    pub id: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
}

/// `extensions.remove {id, profileId?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserExtensionIdParams {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
}

/// `profiles.delete {id}`: deletes a profile **and wipes its WebView2 data** (cookies, cache,
/// storage, extensions) plus everything sl-core keeps for it. `"default"` → `invalidInput`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProfileDeleteParams {
    pub id: String,
}

/// `profiles.clearData`: "Borrar datos de navegación" for one profile. `from`/`to` are ms
/// since the epoch (absent = everything); cookies/cache/site data go through WebView2
/// `ClearBrowsingData*`, history/downloads/permissions also through sl-core.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClearBrowsingDataParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_id: Option<String>,
    /// InPrivate data of a private space (WebView2 only; nothing is in sl-core).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub private: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub from: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub to: Option<i64>,
    #[serde(default)]
    pub history: bool,
    /// Cookies and site data (local storage, IndexedDB, service workers...).
    #[serde(default)]
    pub cookies: bool,
    /// Disk cache and Cache Storage.
    #[serde(default)]
    pub cache: bool,
    #[serde(default)]
    pub downloads: bool,
    /// Remembered permission decisions (sl-core) and WebView2 site settings.
    #[serde(default)]
    pub permissions: bool,
}

impl ClearBrowsingDataParams {
    pub fn anything(&self) -> bool {
        self.history || self.cookies || self.cache || self.downloads || self.permissions
    }

    /// `(from, to)` in ms, validated (`from <= to`, both non-negative). `None` = all time.
    pub fn range(&self) -> Result<Option<(i64, i64)>, &'static str> {
        match (self.from, self.to) {
            (None, None) => Ok(None),
            (from, to) => {
                let from = from.unwrap_or(0);
                let to = to.unwrap_or(i64::MAX / 2);
                if from < 0 || to < from {
                    return Err("rango de fechas no válido");
                }
                Ok(Some((from, to)))
            }
        }
    }
}

/// Card ids of gallery previews (`preview-<widget id>`): sandboxed widget instances with
/// read-only storage that the overlay layer may open (`widget.*` is otherwise base-only).
pub const PREVIEW_CARD_PREFIX: &str = "preview-";

/// A gallery preview id: `preview-` followed by at least one character, and a valid tile
/// id as a whole ([`crate::is_valid_tile_id`]). `sl-core` refuses to store real cards
/// with this prefix (`sl_core::validate::validate_card`), so the two cannot collide.
pub fn is_preview_card(card_id: &str) -> bool {
    card_id.starts_with(PREVIEW_CARD_PREFIX)
        && card_id.len() > PREVIEW_CARD_PREFIX.len()
        && crate::is_valid_tile_id(card_id)
}
