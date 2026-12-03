//! Browser import over IPC (contract addition, see docs/contract-changes.md): one-way import
//! of bookmarks and history from Chrome, Edge or Firefox profiles into a Starlight profile
//! (`import.*`, served by `sl-shell`'s `import_host` on top of the `sl-import` crate).
//!
//! These are the wire types only: `sl-ipc` stays a protocol crate and does not depend on
//! `sl-import`. Only the overlay layer (where Ajustes lives) may call `import.*`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Supported source browsers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ImportBrowser {
    Chrome,
    Edge,
    Firefox,
}

/// A browser profile found on disk (`import.detectBrowsers`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserProfile {
    pub browser: ImportBrowser,
    /// Stable id from detection: `<browser>:<profile folder>` (`chrome:Default`, `edge:Profile 1`,
    /// `firefox:<profile path from profiles.ini>`...).
    pub id: String,
    pub display_name: String,
    /// Shown to the user only; `import.run` never takes a path (the host re-detects).
    pub path: String,
    pub has_bookmarks: bool,
    pub has_history: bool,
}

/// What to import. Absent fields mean `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserImportScope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub bookmarks: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub history: Option<bool>,
}

/// Upper bound accepted for `maxHistoryRows`.
pub const IMPORT_MAX_HISTORY_ROWS: u32 = 200_000;
/// Default for `maxHistoryRows`.
pub const IMPORT_DEFAULT_HISTORY_ROWS: u32 = 100_000;
/// Longest accepted `targetFolderName` (characters).
pub const IMPORT_MAX_FOLDER_NAME: usize = 128;

/// `import.run`: import `(browser, profileId)` (as listed by `import.detectBrowsers`) into
/// Starlight profile `targetProfileId` (default profile when absent). Private profiles are
/// refused with `privateProfile`. Only one import runs at a time (`busy` otherwise).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserImportRunParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target_profile_id: Option<String>,
    pub browser: ImportBrowser,
    pub profile_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scope: Option<BrowserImportScope>,
    /// Clamped to [`IMPORT_MAX_HISTORY_ROWS`]; default [`IMPORT_DEFAULT_HISTORY_ROWS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_history_rows: Option<u32>,
    /// Imported bookmarks go inside a new folder with this name (≤ 128 characters).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target_folder_name: Option<String>,
}

impl BrowserImportRunParams {
    pub fn bookmarks(&self) -> bool {
        self.scope.and_then(|s| s.bookmarks).unwrap_or(true)
    }

    pub fn history(&self) -> bool {
        self.scope.and_then(|s| s.history).unwrap_or(true)
    }

    pub fn history_rows(&self) -> u32 {
        self.max_history_rows.unwrap_or(IMPORT_DEFAULT_HISTORY_ROWS).min(IMPORT_MAX_HISTORY_ROWS)
    }

    /// Trimmed, length-limited folder name; `None` when empty.
    pub fn folder_name(&self) -> Option<String> {
        let name = self.target_folder_name.as_deref()?.trim();
        if name.is_empty() {
            return None;
        }
        Some(name.chars().take(IMPORT_MAX_FOLDER_NAME).collect())
    }
}

/// Summary of a finished import (`import.run` result).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserImportReport {
    pub browser: ImportBrowser,
    pub profile_name: String,
    pub bookmarks_imported: u32,
    pub folders_imported: u32,
    pub bookmarks_skipped: u32,
    pub history_imported: u32,
    pub history_skipped: u32,
    /// Non-fatal problems (a missing `Bookmarks` file...); the rest was imported.
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BrowserImportStage {
    Bookmarks,
    History,
    Done,
}

/// `import.progress` event (sent only to the layer that called `import.run`, throttled).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserImportProgress {
    pub stage: BrowserImportStage,
    /// Items processed in this stage.
    pub done: u32,
    /// History rows to read, when known.
    pub total: Option<u32>,
}
