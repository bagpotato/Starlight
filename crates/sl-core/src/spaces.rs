//! `spaces` table.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::layouts::Layouts;
use crate::model::Space;
use crate::profiles::validate_name;
use crate::util::{new_id, now_ms};
use crate::validate::is_hex_color;

/// Default accent (PLAN §9, `--sl-accent` light).
pub const DEFAULT_ACCENT: &str = "#2F66F5";

/// Input for [`Spaces::create`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NewSpace {
    pub name: String,
    /// Defaults to [`DEFAULT_ACCENT`].
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub wallpaper: Option<Value>,
}

impl NewSpace {
    pub fn named(name: impl Into<String>) -> Self {
        NewSpace { name: name.into(), ..Default::default() }
    }
}

/// Partial update for [`Spaces::update`]. `None` leaves a field unchanged;
/// `wallpaper: Some(None)` clears the wallpaper.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SpaceUpdate {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    /// Absent = unchanged, `null` = clear. Skipped when `None` so a serialize → deserialize
    /// round trip never turns "unchanged" into "clear".
    #[serde(default, with = "double_option", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "unknown"))]
    pub wallpaper: Option<Option<Value>>,
}

mod double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<T: Serialize, S: Serializer>(v: &Option<Option<T>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            None => s.serialize_none(),
            Some(inner) => inner.serialize(s),
        }
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(d).map(Some)
    }
}

/// Space operations. Obtain with [`crate::Store::spaces`].
pub struct Spaces<'a> {
    pub(crate) conn: &'a Connection,
}

type SpaceRow = (String, String, String, String, Option<String>, i64);

impl Spaces<'_> {
    /// Creates a space at the end of the profile's order, with empty layouts.
    pub fn create(&self, profile_id: &str, input: NewSpace) -> Result<Space> {
        let tx = self.conn.unchecked_transaction()?;
        let id = new_id();
        insert_space(&tx, &id, profile_id, &input, None)?;
        tx.commit()?;
        self.require(&id)
    }

    pub fn get(&self, id: &str) -> Result<Option<Space>> {
        let row: Option<SpaceRow> = self
            .conn
            .query_row(
                "SELECT id, profile_id, name, accent, wallpaper, sort_order FROM spaces WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        row.map(|r| self.hydrate(r)).transpose()
    }

    pub fn require(&self, id: &str) -> Result<Space> {
        self.get(id)?.ok_or_else(|| Error::not_found("space", id))
    }

    /// Spaces of a profile in display order, with their layouts.
    pub fn list(&self, profile_id: &str) -> Result<Vec<Space>> {
        let mut st = self.conn.prepare(
            "SELECT id, profile_id, name, accent, wallpaper, sort_order FROM spaces
             WHERE profile_id = ?1 ORDER BY sort_order, created_at",
        )?;
        let rows: Vec<SpaceRow> = st
            .query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(|r| self.hydrate(r)).collect()
    }

    fn hydrate(&self, (id, profile_id, name, accent, wallpaper, order): SpaceRow) -> Result<Space> {
        let wallpaper = wallpaper.map(|w| serde_json::from_str(&w)).transpose()?;
        let layouts = Layouts { conn: self.conn }.all(&id)?;
        Ok(Space { id, profile_id, name, accent, wallpaper, order, layouts })
    }

    pub fn update(&self, id: &str, upd: SpaceUpdate) -> Result<Space> {
        let tx = self.conn.unchecked_transaction()?;
        if tx.query_row("SELECT 1 FROM spaces WHERE id = ?1", [id], |_| Ok(())).optional()?.is_none() {
            return Err(Error::not_found("space", id));
        }
        if let Some(name) = &upd.name {
            validate_name("space", name)?;
            tx.execute("UPDATE spaces SET name = ?2 WHERE id = ?1", params![id, name])?;
        }
        if let Some(accent) = &upd.accent {
            validate_accent(accent)?;
            tx.execute("UPDATE spaces SET accent = ?2 WHERE id = ?1", params![id, accent])?;
        }
        if let Some(wp) = &upd.wallpaper {
            let json = wallpaper_json(wp.as_ref())?;
            tx.execute("UPDATE spaces SET wallpaper = ?2 WHERE id = ?1", params![id, json])?;
        }
        tx.commit()?;
        self.require(id)
    }

    /// Sets the display order. `ids` must be exactly the profile's spaces.
    pub fn reorder(&self, profile_id: &str, ids: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let mut existing: Vec<String> = {
            let mut st = tx.prepare("SELECT id FROM spaces WHERE profile_id = ?1")?;
            st.query_map([profile_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let mut wanted = ids.to_vec();
        existing.sort();
        wanted.sort();
        if existing != wanted {
            return Err(Error::InvalidInput("reorder must list every space of the profile exactly once".into()));
        }
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE spaces SET sort_order = ?2 WHERE id = ?1", params![id, i as i64])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes a space with its cards, layouts and widget state, then renumbers the remaining
    /// spaces of the profile so `order` stays `0..n` without gaps.
    pub fn delete(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let profile: String = tx
            .query_row("SELECT profile_id FROM spaces WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::not_found("space", id))?;
        tx.execute("DELETE FROM widget_state WHERE instance_id IN (SELECT id FROM cards WHERE space_id = ?1)", [id])?;
        tx.execute("DELETE FROM spaces WHERE id = ?1", [id])?;
        renumber(&tx, &profile)?;
        tx.commit()?;
        Ok(())
    }
}

/// Inserts a space row (shared with import). `order: None` appends at the end.
pub(crate) fn insert_space(
    conn: &Connection,
    id: &str,
    profile_id: &str,
    input: &NewSpace,
    order: Option<i64>,
) -> Result<()> {
    crate::profiles::Profiles::is_private(conn, profile_id)?; // existence check
    validate_name("space", &input.name)?;
    if let Some(a) = &input.accent {
        validate_accent(a)?;
    }
    let order = match order {
        Some(o) => o,
        None => conn.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM spaces WHERE profile_id = ?1",
            [profile_id],
            |r| r.get(0),
        )?,
    };
    let wallpaper = wallpaper_json(input.wallpaper.as_ref())?;
    conn.execute(
        "INSERT INTO spaces (id, profile_id, name, accent, wallpaper, sort_order, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            profile_id,
            input.name,
            input.accent.as_deref().unwrap_or(DEFAULT_ACCENT),
            wallpaper,
            order,
            now_ms()
        ],
    )?;
    Ok(())
}

/// Maximum serialized size of a space wallpaper descriptor.
pub const MAX_WALLPAPER_BYTES: usize = 16 * 1024;

pub(crate) fn validate_accent(accent: &str) -> Result<()> {
    if is_hex_color(accent) {
        Ok(())
    } else {
        Err(Error::InvalidInput(format!("accent `{accent}` must be a hex colour (#rgb, #rrggbb...)")))
    }
}

fn wallpaper_json(wp: Option<&Value>) -> Result<Option<String>> {
    let json = wp.filter(|v| !v.is_null()).map(serde_json::to_string).transpose()?;
    if json.as_ref().is_some_and(|j| j.len() > MAX_WALLPAPER_BYTES) {
        return Err(Error::InvalidInput("wallpaper is too large".into()));
    }
    Ok(json)
}

/// Rewrites `sort_order` of a profile's spaces as `0..n`, keeping their relative order.
fn renumber(conn: &Connection, profile_id: &str) -> Result<()> {
    let ids: Vec<String> = {
        let mut st = conn.prepare("SELECT id FROM spaces WHERE profile_id = ?1 ORDER BY sort_order, created_at, rowid")?;
        st.query_map([profile_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    for (i, id) in ids.iter().enumerate() {
        conn.execute("UPDATE spaces SET sort_order = ?2 WHERE id = ?1", params![id, i as i64])?;
    }
    Ok(())
}
