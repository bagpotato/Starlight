//! # sl-import — Browser profile detection and bookmarks/history import
//!
//! Detects installed Chrome, Edge, and Firefox profiles on disk and imports their bookmarks
//! and history into a Starlight [`sl_core::Store`] safely:
//! - Copies locked SQLite databases (`History`, `places.sqlite`) along with `-wal`/`-shm` sidecars
//!   into temporary directories before opening them read-only.
//! - Rejects non-`http`/`https` schemes (`javascript:`, `file:`, `chrome:`, `edge:`, `data:`,
//!   `about:`) and oversized URLs.
//! - Refuses to import into private Starlight profiles.
//! - Never reads or touches cookies, passwords, or autofill stores.

mod chromium;
mod detect;
pub mod error;
mod firefox;
pub mod model;
mod sqlite_copy;
mod time;

use std::collections::HashSet;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use sl_core::{BookmarkImport, NewVisit, Store, Transition};

pub use detect::{detect_browsers, detect_browsers_in, detect_browsers_unix};
pub use error::{ImportError, Result};
pub use model::{
    BrowserKind, BrowserProfile, ImportOptions, ImportProgress, ImportReport, ImportScope, ImportStage,
};
pub use time::{CHROMIUM_EPOCH_OFFSET_US, chromium_us_to_unix_ms, firefox_us_to_unix_ms};

pub(crate) const MAX_URL_LEN: usize = 8192;
const MAX_TITLE_CHARS: usize = 1024;
pub(crate) const MAX_META_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_BOOKMARKS_BYTES: u64 = 32 * 1024 * 1024;
pub(crate) const MAX_SQLITE_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) fn is_symlink_or_reparse(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

pub(crate) fn is_regular_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !is_symlink_or_reparse(&m) && m.is_dir())
}

pub(crate) fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !is_symlink_or_reparse(&m) && m.is_file())
}

pub(crate) fn open_regular_bounded(path: &Path, max_bytes: u64) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if is_symlink_or_reparse(&meta) || !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing symlink, reparse point, or non-regular file",
        ));
    }
    if meta.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("file exceeds {max_bytes} byte limit"),
        ));
    }
    File::open(path)
}

pub(crate) fn read_bounded_utf8(path: &Path, max_bytes: u64) -> io::Result<String> {
    let file = open_regular_bounded(path, max_bytes)?;
    let mut buf = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("file exceeds {max_bytes} byte limit"),
        ));
    }
    String::from_utf8(buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// How the importer reaches the Starlight store. Implemented for [`Store`] (direct) and for
/// `Mutex<Store>` (the shell's shared store): the lock is then taken per batch, never for the
/// whole import, so the UI's own store calls keep flowing while a long history import runs.
pub trait StoreAccess {
    fn with_store(&self, f: &mut dyn FnMut(&Store) -> Result<()>) -> Result<()>;
}

impl StoreAccess for Store {
    fn with_store(&self, f: &mut dyn FnMut(&Store) -> Result<()>) -> Result<()> {
        f(self)
    }
}

impl StoreAccess for Mutex<Store> {
    fn with_store(&self, f: &mut dyn FnMut(&Store) -> Result<()>) -> Result<()> {
        let guard = self.lock().unwrap_or_else(|e| e.into_inner());
        f(&guard)
    }
}

/// Cancellation and progress for [`import_profile_with`].
#[derive(Default, Clone, Copy)]
pub struct ImportControl<'a> {
    /// Set to `true` (from any thread) to stop at the next batch boundary: the call returns
    /// [`ImportError::Cancelled`]. Batches already written stay (bookmarks are one batch).
    pub cancel: Option<&'a AtomicBool>,
    /// Called when a stage starts and after every history batch.
    pub progress: Option<&'a (dyn Fn(&ImportProgress) + Sync)>,
}

impl ImportControl<'_> {
    pub(crate) fn check(&self) -> Result<()> {
        if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(ImportError::Cancelled);
        }
        Ok(())
    }

    pub(crate) fn report(&self, stage: ImportStage, done: usize, total: Option<usize>) {
        if let Some(p) = self.progress {
            p(&ImportProgress { stage, done, total });
        }
    }
}

/// History rows written per store lock.
pub const HISTORY_BATCH: usize = 500;

/// Imports bookmarks and/or history from `source` into Starlight profile `target_profile_id`.
///
/// Refuses missing or private target profiles. Non-fatal per-stage errors (such as a missing
/// `Bookmarks` file when `History` is present) are recorded in [`ImportReport::errors`] so
/// partial imports succeed cleanly.
pub fn import_profile(
    store: &Store,
    target_profile_id: &str,
    source: &BrowserProfile,
    options: &ImportOptions,
) -> Result<ImportReport> {
    import_profile_with(store, target_profile_id, source, options, &ImportControl::default())
}

/// [`import_profile`] with batched store access, progress and cancellation.
pub fn import_profile_with(
    access: &dyn StoreAccess,
    target_profile_id: &str,
    source: &BrowserProfile,
    options: &ImportOptions,
    ctl: &ImportControl<'_>,
) -> Result<ImportReport> {
    access.with_store(&mut |store| {
        let profile = store
            .profiles()
            .get(target_profile_id)?
            .ok_or_else(|| ImportError::NotFound(format!("profile `{target_profile_id}` not found")))?;
        if profile.private {
            return Err(ImportError::PrivateProfile(format!(
                "cannot import into private profile `{target_profile_id}`"
            )));
        }
        Ok(())
    })?;
    if !is_regular_dir(&source.path) {
        return Err(ImportError::InvalidProfile(format!(
            "browser profile directory does not exist: {}",
            source.path.display()
        )));
    }
    ctl.check()?;

    let mut report = ImportReport::new(source.browser, &source.display_name);

    match source.browser {
        BrowserKind::Chrome | BrowserKind::Edge => {
            if options.scope.bookmarks {
                ctl.report(ImportStage::Bookmarks, 0, None);
                chromium::import_bookmarks(access, target_profile_id, &source.path, options, &mut report)?;
                ctl.check()?;
            }
            if options.scope.history {
                chromium::import_history(access, target_profile_id, &source.path, options, ctl, &mut report)?;
            }
        }
        BrowserKind::Firefox => {
            if options.scope.bookmarks || options.scope.history {
                firefox::import_profile_data(access, target_profile_id, &source.path, options, ctl, &mut report)?;
            }
        }
    }
    ctl.report(ImportStage::Done, report.bookmarks_imported + report.history_imported, None);

    Ok(report)
}

/// One history row read from a source browser, waiting to be written.
pub(crate) struct PendingVisit {
    pub url: String,
    pub title: Option<String>,
    pub visit_time_ms: Option<i64>,
    pub transition: Transition,
}

/// Writes buffered history rows (one store lock per [`HISTORY_BATCH`]) and reports progress.
pub(crate) struct HistoryWriter<'a> {
    access: &'a dyn StoreAccess,
    target: &'a str,
    ctl: &'a ImportControl<'a>,
    total: Option<usize>,
    done: usize,
    buf: Vec<PendingVisit>,
    acc: HistoryAccumulator,
}

impl<'a> HistoryWriter<'a> {
    pub(crate) fn new(
        access: &'a dyn StoreAccess,
        target: &'a str,
        ctl: &'a ImportControl<'a>,
        total: Option<usize>,
    ) -> Self {
        ctl.report(ImportStage::History, 0, total);
        Self {
            access,
            target,
            ctl,
            total,
            done: 0,
            buf: Vec::with_capacity(HISTORY_BATCH),
            acc: HistoryAccumulator::default(),
        }
    }

    pub(crate) fn push(&mut self, v: PendingVisit, report: &mut ImportReport) -> Result<()> {
        self.buf.push(v);
        if self.buf.len() >= HISTORY_BATCH {
            self.flush(report)?;
        }
        Ok(())
    }

    pub(crate) fn flush(&mut self, report: &mut ImportReport) -> Result<()> {
        self.ctl.check()?;
        if self.buf.is_empty() {
            return Ok(());
        }
        let batch = std::mem::take(&mut self.buf);
        let n = batch.len();
        let prepared = self.acc.prepare_batch(batch, report);
        if !prepared.is_empty() {
            let target = self.target;
            let mut inserted = 0usize;
            self.access.with_store(&mut |store| {
                inserted = store.history().add_batch(target, &prepared)?;
                Ok(())
            })?;
            report.history_imported += inserted;
            report.history_skipped += prepared.len().saturating_sub(inserted);
        }
        self.done += n;
        self.ctl.report(ImportStage::History, self.done, self.total);
        Ok(())
    }
}

pub(crate) fn truncate_title(title: &str) -> String {
    if title.chars().count() <= MAX_TITLE_CHARS {
        title.to_owned()
    } else {
        title.chars().take(MAX_TITLE_CHARS).collect()
    }
}

pub(crate) fn is_valid_url(url: &str) -> bool {
    !url.is_empty() && url.len() <= MAX_URL_LEN && sl_core::is_web_url(url)
}

pub(crate) struct BookmarkAccumulator {
    max_nodes: usize,
    max_depth: usize,
    total_nodes: usize,
    seen_urls: HashSet<String>,
    pub bookmarks_imported: usize,
    pub folders_imported: usize,
    pub bookmarks_skipped: usize,
}

impl BookmarkAccumulator {
    pub(crate) fn new(options: &ImportOptions) -> Self {
        let has_wrapper = options
            .target_folder_name
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let base_max_nodes = options.max_bookmarks.min(sl_core::MAX_BOOKMARK_IMPORT);
        let base_max_depth = options.max_bookmark_depth.min(sl_core::MAX_BOOKMARK_DEPTH);
        Self {
            max_nodes: if has_wrapper {
                base_max_nodes.saturating_sub(1)
            } else {
                base_max_nodes
            },
            max_depth: if has_wrapper {
                base_max_depth.saturating_sub(1)
            } else {
                base_max_depth
            },
            total_nodes: 0,
            seen_urls: HashSet::new(),
            bookmarks_imported: 0,
            folders_imported: 0,
            bookmarks_skipped: 0,
        }
    }

    pub(crate) fn reserve_folder(&mut self, depth: usize) -> bool {
        if depth > self.max_depth || self.total_nodes >= self.max_nodes {
            return false;
        }
        self.total_nodes += 1;
        self.folders_imported += 1;
        true
    }

    pub(crate) fn accept_bookmark(
        &mut self,
        title: &str,
        url: &str,
        added_at: Option<i64>,
        depth: usize,
    ) -> Option<BookmarkImport> {
        if depth > self.max_depth || self.total_nodes >= self.max_nodes || !is_valid_url(url) {
            self.bookmarks_skipped += 1;
            return None;
        }
        if !self.seen_urls.insert(url.to_owned()) {
            self.bookmarks_skipped += 1;
            return None;
        }
        self.total_nodes += 1;
        self.bookmarks_imported += 1;
        Some(BookmarkImport::Bookmark {
            title: truncate_title(title),
            url: url.to_owned(),
            added_at,
        })
    }

    pub(crate) fn commit(
        mut self,
        access: &dyn StoreAccess,
        target_profile_id: &str,
        mut tree: Vec<BookmarkImport>,
        target_folder_name: Option<&str>,
        report: &mut ImportReport,
    ) -> Result<()> {
        if tree.is_empty() {
            report.bookmarks_skipped += self.bookmarks_skipped;
            return Ok(());
        }
        if let Some(folder_name) = target_folder_name.filter(|s| !s.trim().is_empty()) {
            tree = vec![BookmarkImport::Folder {
                title: truncate_title(folder_name),
                children: tree,
            }];
            self.folders_imported += 1;
        }
        access.with_store(&mut |store| {
            store.bookmarks().import(target_profile_id, None, &tree)?;
            Ok(())
        })?;
        report.bookmarks_imported += self.bookmarks_imported;
        report.folders_imported += self.folders_imported;
        report.bookmarks_skipped += self.bookmarks_skipped;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct HistoryAccumulator {
    seen: HashSet<(String, i64)>,
}

impl HistoryAccumulator {
    pub(crate) fn prepare_batch(
        &mut self,
        batch: Vec<PendingVisit>,
        report: &mut ImportReport,
    ) -> Vec<NewVisit> {
        let mut out = Vec::with_capacity(batch.len());
        for v in batch {
            let Some(visit_time) = v.visit_time_ms else {
                report.history_skipped += 1;
                continue;
            };
            if !is_valid_url(&v.url) {
                report.history_skipped += 1;
                continue;
            }
            if !self.seen.insert((v.url.clone(), visit_time)) {
                report.history_skipped += 1;
                continue;
            }
            out.push(NewVisit {
                url: v.url,
                title: v.title.map(|t| truncate_title(&t)),
                visit_time,
                transition: v.transition,
            });
        }
        out
    }
}
