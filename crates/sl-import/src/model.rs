//! Public data types for browser detection and import.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Supported source browsers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrowserKind {
    Chrome,
    Edge,
    Firefox,
}

impl BrowserKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BrowserKind::Chrome => "chrome",
            BrowserKind::Edge => "edge",
            BrowserKind::Firefox => "firefox",
        }
    }
}

impl fmt::Display for BrowserKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BrowserKind::Chrome => f.write_str("Chrome"),
            BrowserKind::Edge => f.write_str("Edge"),
            BrowserKind::Firefox => f.write_str("Firefox"),
        }
    }
}

/// A detected source browser profile on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserProfile {
    pub browser: BrowserKind,
    pub id: String,
    pub display_name: String,
    pub path: PathBuf,
    pub has_bookmarks: bool,
    pub has_history: bool,
}

/// Which categories to import from a browser profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportScope {
    pub bookmarks: bool,
    pub history: bool,
}

impl Default for ImportScope {
    fn default() -> Self {
        Self { bookmarks: true, history: true }
    }
}

/// Options controlling how an import runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct ImportOptions {
    pub scope: ImportScope,
    pub max_history_rows: usize,
    pub max_bookmarks: usize,
    pub max_bookmark_depth: usize,
    pub target_folder_name: Option<String>,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            scope: ImportScope::default(),
            max_history_rows: 100_000,
            max_bookmarks: sl_core::MAX_BOOKMARK_IMPORT,
            max_bookmark_depth: sl_core::MAX_BOOKMARK_DEPTH,
            target_folder_name: None,
        }
    }
}

/// Summary of a completed (or partially completed) import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub browser: BrowserKind,
    pub profile_name: String,
    pub bookmarks_imported: usize,
    pub folders_imported: usize,
    pub bookmarks_skipped: usize,
    pub history_imported: usize,
    pub history_skipped: usize,
    pub errors: Vec<String>,
}

impl ImportReport {
    pub(crate) fn new(browser: BrowserKind, profile_name: impl Into<String>) -> Self {
        Self {
            browser,
            profile_name: profile_name.into(),
            bookmarks_imported: 0,
            folders_imported: 0,
            bookmarks_skipped: 0,
            history_imported: 0,
            history_skipped: 0,
            errors: Vec::new(),
        }
    }
}

/// Stage reported by [`ImportProgress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportStage {
    Bookmarks,
    History,
    Done,
}

/// Progress of a running import (`total` = history rows to read, when known).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgress {
    pub stage: ImportStage,
    pub done: usize,
    pub total: Option<usize>,
}
