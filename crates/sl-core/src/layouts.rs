//! `layouts` table: one row per (space, breakpoint). Saving one breakpoint never touches others.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::{Breakpoint, LayoutItem, validate_layout};
use crate::util::now_ms;

/// Maximum items per stored layout.
pub const MAX_LAYOUT_ITEMS: usize = 4096;
/// Maximum `y + h` of a layout item.
pub const MAX_LAYOUT_ROWS: u32 = 100_000;

/// A stored layout with its version (incremented on every save, starting at 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub space_id: String,
    pub breakpoint: Breakpoint,
    pub items: Vec<LayoutItem>,
    pub version: i64,
}

/// Layout operations. Obtain with [`crate::Store::layouts`].
pub struct Layouts<'a> {
    pub(crate) conn: &'a Connection,
}

impl Layouts<'_> {
    /// Saves the layout of one breakpoint and returns its new version.
    ///
    /// Every item must be a card of `space_id`, fit the breakpoint's columns (`x + w <= cols`)
    /// and the layout may hold at most [`MAX_LAYOUT_ITEMS`] items.
    pub fn save(&self, space_id: &str, bp: Breakpoint, items: &[LayoutItem]) -> Result<i64> {
        validate_layout(items)?;
        if items.len() > MAX_LAYOUT_ITEMS {
            return Err(Error::InvalidInput(format!("layout has more than {MAX_LAYOUT_ITEMS} items")));
        }
        let exists = self.conn.query_row("SELECT 1 FROM spaces WHERE id = ?1", [space_id], |_| Ok(())).optional()?;
        if exists.is_none() {
            return Err(Error::not_found("space", space_id));
        }
        let cols = bp.columns();
        for it in items {
            if it.x.checked_add(it.w).is_none_or(|r| r > cols) {
                return Err(Error::InvalidInput(format!("layout item `{}` exceeds {cols} columns ({bp})", it.i)));
            }
            if it.y.checked_add(it.h).is_none_or(|b| b > MAX_LAYOUT_ROWS) {
                return Err(Error::InvalidInput(format!("layout item `{}` exceeds {MAX_LAYOUT_ROWS} rows", it.i)));
            }
        }
        if !items.is_empty() {
            let cards: HashSet<String> = {
                let mut st = self.conn.prepare("SELECT id FROM cards WHERE space_id = ?1")?;
                st.query_map([space_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
            };
            if let Some(it) = items.iter().find(|it| !cards.contains(&it.i)) {
                return Err(Error::InvalidInput(format!("layout item `{}` is not a card of space `{space_id}`", it.i)));
            }
        }
        let json = serde_json::to_string(items)?;
        let res = self.conn.query_row(
            "INSERT INTO layouts (space_id, breakpoint, json, version, updated_at) VALUES (?1, ?2, ?3, 1, ?4)
             ON CONFLICT (space_id, breakpoint) DO UPDATE
               SET json = excluded.json, version = layouts.version + 1, updated_at = excluded.updated_at
             RETURNING version",
            params![space_id, bp.as_str(), json, now_ms()],
            |r| r.get(0),
        );
        match res {
            Ok(v) => Ok(v),
            Err(rusqlite::Error::SqliteFailure(f, _)) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
                Err(Error::not_found("space", space_id))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Saves only if the stored version still equals `expected` (0 = none stored yet).
    /// Returns `Ok(None)` on a version conflict.
    pub fn save_if_version(
        &self,
        space_id: &str,
        bp: Breakpoint,
        items: &[LayoutItem],
        expected: i64,
    ) -> Result<Option<i64>> {
        let tx = self.conn.unchecked_transaction()?;
        let l = Layouts { conn: &tx };
        let current = l.get(space_id, bp)?.map_or(0, |l| l.version);
        if current != expected {
            return Ok(None);
        }
        let v = l.save(space_id, bp, items)?;
        tx.commit()?;
        Ok(Some(v))
    }

    pub fn get(&self, space_id: &str, bp: Breakpoint) -> Result<Option<Layout>> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT json, version FROM layouts WHERE space_id = ?1 AND breakpoint = ?2",
                params![space_id, bp.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(json, version)| {
            Ok(Layout { space_id: space_id.to_owned(), breakpoint: bp, items: serde_json::from_str(&json)?, version })
        })
        .transpose()
    }

    /// All stored breakpoints of a space. Missing breakpoints are absent (the UI regenerates them).
    pub fn all(&self, space_id: &str) -> Result<BTreeMap<Breakpoint, Vec<LayoutItem>>> {
        let mut st = self.conn.prepare("SELECT breakpoint, json FROM layouts WHERE space_id = ?1")?;
        let rows: Vec<(String, String)> =
            st.query_map([space_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut out = BTreeMap::new();
        for (bp, json) in rows {
            out.insert(bp.parse()?, serde_json::from_str(&json)?);
        }
        Ok(out)
    }

    /// Deletes one breakpoint's layout.
    pub fn delete(&self, space_id: &str, bp: Breakpoint) -> Result<()> {
        self.conn
            .execute("DELETE FROM layouts WHERE space_id = ?1 AND breakpoint = ?2", params![space_id, bp.as_str()])?;
        Ok(())
    }
}
