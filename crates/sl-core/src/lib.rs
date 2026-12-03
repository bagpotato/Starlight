//! # sl-core — Starlight data layer
//!
//! A synchronous store on SQLite (`rusqlite`, bundled). Types follow `PLAN.md` §5 and
//! serialize in camelCase so they can be exposed unchanged through `store.*` IPC calls.
//!
//! ```
//! use sl_core::{Card, NewSpace, Store, DEFAULT_PROFILE_ID};
//! let store = Store::open_in_memory().unwrap();
//! let space = store.spaces().create(DEFAULT_PROFILE_ID, NewSpace::named("Trabajo")).unwrap();
//! store.cards().insert(&space.id, &Card::web("https://example.com")).unwrap();
//! ```
//!
//! ## Threading
//! [`Store`] is `Send` but **not** `Sync`, and every call blocks on disk I/O. Async callers
//! should own it behind a `Mutex<Store>` (or on a dedicated thread) and call it from
//! `tokio::task::spawn_blocking`. Accessors such as [`Store::spaces`] just borrow the
//! connection and are free to create.

mod error;
mod migrations;
mod model;
mod util;
mod validate;

mod bookmarks;
mod cards;
mod downloads;
mod export;
mod extensions;
mod history;
mod layouts;
mod permissions;
mod profiles;
mod session;
mod settings;
mod spaces;
mod widgets;

use std::path::Path;

use rusqlite::Connection;

pub use bookmarks::{BookmarkImport, BookmarkKind, BookmarkNode, Bookmarks, MAX_BOOKMARK_DEPTH, MAX_BOOKMARK_IMPORT};
pub use cards::Cards;
pub use downloads::{Download, DownloadState, Downloads, NewDownload};
pub use error::{Error, Result};
pub use export::{
    EXPORT_VERSION, ExportBundle, MAX_IMPORT_BYTES, MAX_IMPORT_CARDS, MAX_IMPORT_SPACES, ExportCard, ExportLayout, ExportSpace, ImportOptions, ImportReport, Transfer,
};
pub use extensions::{Extension, Extensions};
pub use history::{
    ActivityHeatmap, HeatmapQuery, History, MAX_QUERY_LIMIT, HistoryEntry, HistoryQuery, NewVisit, SiteActivity, Transition,
};
pub use layouts::{Layout, Layouts};
pub use migrations::latest_version as latest_schema_version;
pub use model::{Breakpoint, Card, CardId, LayoutItem, Profile, Space};
pub use permissions::{Permission, PermissionDecision, Permissions};
pub use profiles::Profiles;
pub use session::{Session, SessionCard, SessionSnapshot, SessionSpace};
pub use settings::{MAX_LIVE_TILES, MAX_USER_CSS_BYTES, Density, NewCardPlacement, Settings, SettingsStore, Theme};
pub use spaces::{NewSpace, SpaceUpdate, Spaces};
pub use util::now_ms;
pub use validate::{
    is_hex_color, is_valid_host_pattern, is_valid_package_id, is_valid_package_relative_path,
    is_valid_permission_kind, is_web_url, normalize_origin, resolve_under_root, validate_local_path,
    validate_package_id, validate_widget_manifest,
};
pub use widgets::{MAX_WIDGET_STATE_KEYS, WidgetPackage, WidgetPackages, WidgetState};

/// Id of the (non-private) profile created by the first migration.
pub const DEFAULT_PROFILE_ID: &str = "default";

/// Handle to the Starlight database. See the crate docs for threading rules.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (creating if needed) the database at `path` and runs pending migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        // busy_timeout first: switching to WAL needs a lock another process may hold.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // WAL: committed transactions survive a killed process.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let store = Self::init(conn)?;
        // Private profiles live only for one run: anything left by a crash is wiped now.
        store.sweep_private_profiles()?;
        Ok(store)
    }

    /// Opens a fresh in-memory database (tests, throwaway stores).
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // Deleted rows (history, private profiles...) are overwritten with zeros on disk.
        conn.pragma_update(None, "secure_delete", "ON")?;
        migrations::run(&mut conn)?;
        Ok(Store { conn })
    }

    /// Deletes every private profile (and, by cascade, all its data). Called by [`Store::open`];
    /// the host may also call it when the last private window closes. Returns how many were removed.
    pub fn sweep_private_profiles(&self) -> Result<usize> {
        let ids: Vec<String> = {
            let mut st = self.conn.prepare("SELECT id FROM profiles WHERE private = 1 AND id <> ?1")?;
            st.query_map([DEFAULT_PROFILE_ID], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            self.profiles().delete(id)?;
        }
        Ok(ids.len())
    }

    /// Current schema version.
    pub fn schema_version(&self) -> Result<i64> {
        migrations::current_version(&self.conn)
    }

    pub fn profiles(&self) -> Profiles<'_> {
        Profiles { conn: &self.conn }
    }
    pub fn spaces(&self) -> Spaces<'_> {
        Spaces { conn: &self.conn }
    }
    pub fn cards(&self) -> Cards<'_> {
        Cards { conn: &self.conn }
    }
    pub fn layouts(&self) -> Layouts<'_> {
        Layouts { conn: &self.conn }
    }
    pub fn history(&self) -> History<'_> {
        History { conn: &self.conn }
    }
    pub fn bookmarks(&self) -> Bookmarks<'_> {
        Bookmarks { conn: &self.conn }
    }
    pub fn downloads(&self) -> Downloads<'_> {
        Downloads { conn: &self.conn }
    }
    pub fn permissions(&self) -> Permissions<'_> {
        Permissions { conn: &self.conn }
    }
    pub fn widget_packages(&self) -> WidgetPackages<'_> {
        WidgetPackages { conn: &self.conn }
    }
    pub fn widget_state(&self) -> WidgetState<'_> {
        WidgetState { conn: &self.conn }
    }
    pub fn extensions(&self) -> Extensions<'_> {
        Extensions { conn: &self.conn }
    }
    pub fn settings(&self) -> SettingsStore<'_> {
        SettingsStore { conn: &self.conn }
    }
    pub fn session(&self) -> Session<'_> {
        Session { conn: &self.conn }
    }
    /// Layout export / import ([`ExportBundle`]).
    pub fn transfer(&self) -> Transfer<'_> {
        Transfer { conn: &self.conn }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn store_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<super::Store>();
    }

    #[test]
    fn pragmas_are_set() {
        let s = super::Store::open_in_memory().unwrap();
        let get = |name: &str| -> i64 { s.conn.pragma_query_value(None, name, |r| r.get(0)).unwrap() };
        assert_eq!(get("secure_delete"), 1);
        assert_eq!(get("foreign_keys"), 1);
        assert_eq!(get("busy_timeout"), 5000);
    }
}
