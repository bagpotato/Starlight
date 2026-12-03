//! `widget_packages` (installed widgets) and `widget_state` (per-instance key/value storage
//! behind `sl.storage`).

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::util::now_ms;
use crate::validate::{resolve_under_root, validate_local_path, validate_widget_manifest};

/// An installed widget package (PLAN §8.2 manifest kept verbatim in `manifest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct WidgetPackage {
    pub id: String,
    pub version: String,
    pub manifest: Value,
    pub enabled: bool,
    pub installed_path: String,
    pub installed_at: i64,
}

/// Widget package operations. Obtain with [`crate::Store::widget_packages`].
pub struct WidgetPackages<'a> {
    pub(crate) conn: &'a Connection,
}

const COLS: &str = "id, version, manifest, enabled, installed_path, installed_at";

fn row_to_pkg(r: &Row<'_>) -> rusqlite::Result<(WidgetPackage, String)> {
    Ok((
        WidgetPackage {
            id: r.get(0)?,
            version: r.get(1)?,
            manifest: Value::Null,
            enabled: r.get(3)?,
            installed_path: r.get(4)?,
            installed_at: r.get(5)?,
        },
        r.get(2)?,
    ))
}

fn finish((mut p, m): (WidgetPackage, String)) -> Result<WidgetPackage> {
    p.manifest = serde_json::from_str(&m)?;
    Ok(p)
}

/// Maximum serialized size of one `widget_state` value.
pub const MAX_WIDGET_STATE_VALUE_BYTES: usize = 256 * 1024;
/// Maximum length of a `widget_state` key.
pub const MAX_WIDGET_STATE_KEY_LEN: usize = 256;
/// Maximum number of keys one widget instance may store (same as
/// [`crate::MAX_IMPORT_STATE_KEYS`] for imported bundles).
pub const MAX_WIDGET_STATE_KEYS: usize = crate::export::MAX_IMPORT_STATE_KEYS;

impl WidgetPackages<'_> {
    /// Installs or upgrades a package. The manifest must pass [`validate_widget_manifest`]
    /// (safe `id`, `name`, `version`, `apiVersion >= 1`, relative `entry`/`icon`, well-formed
    /// `permissions`). `installed_path` must be an absolute local path without `..`, UNC,
    /// device or ADS parts ([`crate::validate_local_path`]). Keeps the `enabled` flag on upgrade.
    ///
    /// Prefer [`Self::install_in`], which also pins the path under the host's widget directory.
    pub fn install(&self, manifest: &Value, installed_path: &str) -> Result<WidgetPackage> {
        validate_local_path(installed_path)?;
        self.write(manifest, installed_path)
    }

    /// Like [`Self::install`], but `installed_path` is canonicalized (symlinks/junctions
    /// resolved; it must exist) and must lie strictly inside `root` — the widgets directory
    /// chosen by the host, never by the UI. The canonical path is what gets stored.
    pub fn install_in(&self, manifest: &Value, installed_path: &str, root: &Path) -> Result<WidgetPackage> {
        let canon = resolve_under_root(installed_path, root)?;
        let canon = canon.to_str().ok_or_else(|| Error::InvalidInput("path is not valid UTF-8".into()))?;
        self.write(manifest, canon)
    }

    fn write(&self, manifest: &Value, installed_path: &str) -> Result<WidgetPackage> {
        validate_widget_manifest(manifest)?;
        let id = manifest.get("id").and_then(Value::as_str).unwrap_or_default();
        let version = manifest.get("version").and_then(Value::as_str).unwrap_or_default();
        // NTFS folders and the TOFU pin are case-insensitive: `COM.ACME.W` must not shadow `com.acme.w`.
        let clash: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM widget_packages WHERE lower(id) = lower(?1) AND id <> ?1 LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(other) = clash {
            return Err(Error::InvalidInput(format!("widget id `{id}` differs only in case from installed `{other}`")));
        }
        self.conn.execute(
            "INSERT INTO widget_packages (id, version, manifest, enabled, installed_path, installed_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET version = excluded.version, manifest = excluded.manifest,
               installed_path = excluded.installed_path, installed_at = excluded.installed_at",
            params![id, version, serde_json::to_string(manifest)?, installed_path, now_ms()],
        )?;
        self.require(id)
    }

    pub fn get(&self, id: &str) -> Result<Option<WidgetPackage>> {
        self.conn
            .query_row(&format!("SELECT {COLS} FROM widget_packages WHERE id = ?1"), [id], row_to_pkg)
            .optional()?
            .map(finish)
            .transpose()
    }

    pub fn require(&self, id: &str) -> Result<WidgetPackage> {
        self.get(id)?.ok_or_else(|| Error::not_found("widget package", id))
    }

    pub fn list(&self) -> Result<Vec<WidgetPackage>> {
        let mut st = self.conn.prepare(&format!("SELECT {COLS} FROM widget_packages ORDER BY id"))?;
        let rows: Vec<_> = st.query_map([], row_to_pkg)?.collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(finish).collect()
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        if self.conn.execute("UPDATE widget_packages SET enabled = ?2 WHERE id = ?1", params![id, enabled])? == 0 {
            return Err(Error::not_found("widget package", id));
        }
        Ok(())
    }

    /// Removes the package record (cards using it stay; the UI shows them as missing).
    pub fn uninstall(&self, id: &str) -> Result<()> {
        if self.conn.execute("DELETE FROM widget_packages WHERE id = ?1", [id])? == 0 {
            return Err(Error::not_found("widget package", id));
        }
        Ok(())
    }
}

/// Per-instance widget storage. Obtain with [`crate::Store::widget_state`].
/// `instance_id` is the widget card id; deleting the card clears its state.
pub struct WidgetState<'a> {
    pub(crate) conn: &'a Connection,
}

impl WidgetState<'_> {
    pub fn get(&self, instance_id: &str, key: &str) -> Result<Option<Value>> {
        let v: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM widget_state WHERE instance_id = ?1 AND key = ?2",
                params![instance_id, key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v.map(|v| serde_json::from_str(&v)).transpose()?)
    }

    /// Stores one key. Keys are 1..=256 bytes; values at most 256 KiB of JSON; at most
    /// [`MAX_WIDGET_STATE_KEYS`] keys per instance (the same cap `transfer.import` applies).
    ///
    /// Instances whose card lives in a space of a **private** profile are refused: their
    /// state must stay in memory on the host side and never reach the database. (Instance
    /// ids the store does not know as cards cannot be checked here.)
    pub fn set(&self, instance_id: &str, key: &str, value: &Value) -> Result<()> {
        if instance_id.is_empty() || instance_id.len() > 128 {
            return Err(Error::InvalidInput("widget instance id must be 1..=128 bytes".into()));
        }
        if key.is_empty() || key.len() > MAX_WIDGET_STATE_KEY_LEN {
            return Err(Error::InvalidInput("widget state key must be 1..=256 bytes".into()));
        }
        let json = serde_json::to_string(value)?;
        if json.len() > MAX_WIDGET_STATE_VALUE_BYTES {
            return Err(Error::InvalidInput("widget state value is too large".into()));
        }
        if self.instance_is_private(instance_id)? {
            return Err(Error::InvalidInput("widget state of a private profile is not stored".into()));
        }
        let (keys, exists): (i64, bool) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(key = ?2), 0) > 0 FROM widget_state WHERE instance_id = ?1",
            params![instance_id, key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if !exists && keys >= MAX_WIDGET_STATE_KEYS as i64 {
            return Err(Error::InvalidInput(format!("a widget instance can store at most {MAX_WIDGET_STATE_KEYS} keys")));
        }
        self.conn.execute(
            "INSERT INTO widget_state (instance_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (instance_id, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![instance_id, key, json, now_ms()],
        )?;
        Ok(())
    }

    /// Whether `instance_id` is a card stored in a space of a private profile.
    fn instance_is_private(&self, instance_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT p.private FROM cards c JOIN spaces s ON s.id = c.space_id
                 JOIN profiles p ON p.id = s.profile_id WHERE c.id = ?1",
                [instance_id],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    pub fn delete(&self, instance_id: &str, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM widget_state WHERE instance_id = ?1 AND key = ?2", params![instance_id, key])?;
        Ok(())
    }

    /// Every key of one instance.
    pub fn all(&self, instance_id: &str) -> Result<BTreeMap<String, Value>> {
        let mut st = self.conn.prepare("SELECT key, value FROM widget_state WHERE instance_id = ?1")?;
        let rows: Vec<(String, String)> =
            st.query_map([instance_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(|(k, v)| Ok((k, serde_json::from_str(&v)?))).collect()
    }

    pub fn clear(&self, instance_id: &str) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM widget_state WHERE instance_id = ?1", [instance_id])?)
    }
}
