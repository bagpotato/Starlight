//! `extensions` table: unpacked browser extensions per profile (PLAN §7).

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::util::now_ms;
use crate::validate::{resolve_under_root, validate_local_path, validate_package_id};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    pub id: String,
    pub profile_id: String,
    pub name: String,
    pub path: String,
    pub enabled: bool,
    pub installed_at: i64,
}

/// Extension operations. Obtain with [`crate::Store::extensions`].
pub struct Extensions<'a> {
    pub(crate) conn: &'a Connection,
}

fn row_to_ext(r: &Row<'_>) -> rusqlite::Result<Extension> {
    Ok(Extension {
        id: r.get(0)?,
        profile_id: r.get(1)?,
        name: r.get(2)?,
        path: r.get(3)?,
        enabled: r.get(4)?,
        installed_at: r.get(5)?,
    })
}

impl Extensions<'_> {
    /// Records (or updates) an extension added through WebView2 `AddBrowserExtension`.
    /// `id` must be a safe id ([`crate::is_valid_package_id`]) and `path` an absolute local path
    /// without `..`, UNC (`\\host\share`), device or ADS parts ([`crate::validate_local_path`]).
    ///
    /// Prefer [`Self::add_in`], which also pins the path under the host's extensions directory.
    pub fn add(&self, profile_id: &str, id: &str, name: &str, path: &str) -> Result<()> {
        validate_local_path(path)?;
        self.write(profile_id, id, name, path)
    }

    /// Like [`Self::add`], but `path` is canonicalized (it must exist) and must lie strictly
    /// inside `root`, a directory chosen by the host. The canonical path is stored.
    pub fn add_in(&self, profile_id: &str, id: &str, name: &str, path: &str, root: &Path) -> Result<()> {
        let canon = resolve_under_root(path, root)?;
        let canon = canon.to_str().ok_or_else(|| Error::InvalidInput("path is not valid UTF-8".into()))?;
        self.write(profile_id, id, name, canon)
    }

    fn write(&self, profile_id: &str, id: &str, name: &str, path: &str) -> Result<()> {
        validate_package_id(id)?;
        if name.trim().is_empty() || name.chars().count() > 256 || name.chars().any(char::is_control) {
            return Err(Error::InvalidInput("extension name must be 1..=256 printable characters".into()));
        }
        crate::profiles::Profiles::is_private(self.conn, profile_id)?; // existence check
        // Extension folders live on case-insensitive NTFS: refuse ids that differ only in case.
        let clash: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM extensions WHERE profile_id = ?1 AND lower(id) = lower(?2) AND id <> ?2 LIMIT 1",
                params![profile_id, id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(other) = clash {
            return Err(Error::InvalidInput(format!("extension id `{id}` differs only in case from `{other}`")));
        }
        self.conn.execute(
            "INSERT INTO extensions (id, profile_id, name, path, enabled, installed_at) VALUES (?1, ?2, ?3, ?4, 1, ?5)
             ON CONFLICT (profile_id, id) DO UPDATE SET name = excluded.name, path = excluded.path",
            params![id, profile_id, name, path, now_ms()],
        )?;
        Ok(())
    }

    pub fn list(&self, profile_id: &str) -> Result<Vec<Extension>> {
        let mut st = self.conn.prepare(
            "SELECT id, profile_id, name, path, enabled, installed_at FROM extensions WHERE profile_id = ?1 ORDER BY name",
        )?;
        let rows = st.query_map([profile_id], row_to_ext)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn set_enabled(&self, profile_id: &str, id: &str, enabled: bool) -> Result<()> {
        if self.conn.execute(
            "UPDATE extensions SET enabled = ?3 WHERE profile_id = ?1 AND id = ?2",
            params![profile_id, id, enabled],
        )? == 0
        {
            return Err(Error::not_found("extension", id));
        }
        Ok(())
    }

    pub fn remove(&self, profile_id: &str, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM extensions WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        Ok(())
    }
}
