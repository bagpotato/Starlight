//! `permissions` table: decision per (profile, origin, kind).

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::util::now_ms;
use crate::validate::{is_valid_permission_kind, normalize_origin};

/// Normalized origin for lookups; `None` when it cannot be an http(s) origin.
fn lookup_origin(origin: &str) -> Option<String> {
    normalize_origin(origin).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "StoredPermissionDecision"))]
#[serde(rename_all = "camelCase")]
pub enum PermissionDecision {
    Allow,
    Deny,
    Ask,
}

impl PermissionDecision {
    fn as_str(self) -> &'static str {
        match self {
            PermissionDecision::Allow => "allow",
            PermissionDecision::Deny => "deny",
            PermissionDecision::Ask => "ask",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "allow" => PermissionDecision::Allow,
            "deny" => PermissionDecision::Deny,
            _ => PermissionDecision::Ask,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub profile_id: String,
    pub origin: String,
    /// e.g. `camera`, `microphone`, `geolocation`, `notifications`, `clipboardRead`.
    pub kind: String,
    pub decision: PermissionDecision,
    /// `false` = valid for this run only; dropped by [`Permissions::clear_session_only`].
    pub remembered: bool,
    pub updated_at: i64,
}

/// Permission operations. Obtain with [`crate::Store::permissions`].
pub struct Permissions<'a> {
    pub(crate) conn: &'a Connection,
}

const COLS: &str = "profile_id, origin, kind, decision, remembered, updated_at";

fn row_to_perm(r: &Row<'_>) -> rusqlite::Result<Permission> {
    Ok(Permission {
        profile_id: r.get(0)?,
        origin: r.get(1)?,
        kind: r.get(2)?,
        decision: PermissionDecision::parse(&r.get::<_, String>(3)?),
        remembered: r.get(4)?,
        updated_at: r.get(5)?,
    })
}

impl Permissions<'_> {
    /// Stores (upserts) a decision. `origin` is normalized with [`normalize_origin`]
    /// (`HTTPS://User@Example.com:443/x` → `https://example.com`; only http/https) and `kind`
    /// must be a camelCase identifier ([`crate::is_valid_permission_kind`]).
    ///
    /// For a **private** profile nothing is written; the returned [`Permission`] is the
    /// decision as it would have been stored (the host may keep it in memory for the run).
    pub fn set(
        &self,
        profile_id: &str,
        origin: &str,
        kind: &str,
        decision: PermissionDecision,
        remembered: bool,
    ) -> Result<Permission> {
        if origin.is_empty() || kind.is_empty() {
            return Err(Error::InvalidInput("permission origin and kind are required".into()));
        }
        let origin = normalize_origin(origin)?;
        if !is_valid_permission_kind(kind) {
            return Err(Error::InvalidInput(format!("invalid permission kind `{kind}`")));
        }
        let private = crate::profiles::Profiles::is_private(self.conn, profile_id)?;
        let perm = Permission {
            profile_id: profile_id.to_owned(),
            origin,
            kind: kind.to_owned(),
            decision,
            remembered,
            updated_at: now_ms(),
        };
        if private {
            return Ok(perm);
        }
        self.conn.execute(
            "INSERT INTO permissions (profile_id, origin, kind, decision, remembered, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (profile_id, origin, kind) DO UPDATE
               SET decision = excluded.decision, remembered = excluded.remembered, updated_at = excluded.updated_at",
            params![perm.profile_id, perm.origin, perm.kind, decision.as_str(), remembered, perm.updated_at],
        )?;
        Ok(perm)
    }

    /// Stored decision. `origin` is normalized like in [`Self::set`]; an origin that cannot be
    /// normalized has no stored decision.
    pub fn get(&self, profile_id: &str, origin: &str, kind: &str) -> Result<Option<Permission>> {
        let Some(origin) = lookup_origin(origin) else { return Ok(None) };
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLS} FROM permissions WHERE profile_id = ?1 AND origin = ?2 AND kind = ?3"),
                params![profile_id, origin, kind],
                row_to_perm,
            )
            .optional()?)
    }

    /// Effective decision: the stored one or `Ask`.
    pub fn decision(&self, profile_id: &str, origin: &str, kind: &str) -> Result<PermissionDecision> {
        Ok(self.get(profile_id, origin, kind)?.map_or(PermissionDecision::Ask, |p| p.decision))
    }

    pub fn list(&self, profile_id: &str) -> Result<Vec<Permission>> {
        let mut st =
            self.conn.prepare(&format!("SELECT {COLS} FROM permissions WHERE profile_id = ?1 ORDER BY origin, kind"))?;
        let rows = st.query_map([profile_id], row_to_perm)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn list_origin(&self, profile_id: &str, origin: &str) -> Result<Vec<Permission>> {
        let origin = lookup_origin(origin).unwrap_or_else(|| origin.to_owned());
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLS} FROM permissions WHERE profile_id = ?1 AND origin = ?2 ORDER BY kind"
        ))?;
        let rows = st.query_map(params![profile_id, origin], row_to_perm)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn remove(&self, profile_id: &str, origin: &str, kind: &str) -> Result<()> {
        let origin = lookup_origin(origin).unwrap_or_else(|| origin.to_owned());
        self.conn.execute(
            "DELETE FROM permissions WHERE profile_id = ?1 AND origin = ?2 AND kind = ?3",
            params![profile_id, origin, kind],
        )?;
        Ok(())
    }

    pub fn clear_origin(&self, profile_id: &str, origin: &str) -> Result<usize> {
        let origin = lookup_origin(origin).unwrap_or_else(|| origin.to_owned());
        Ok(self
            .conn
            .execute("DELETE FROM permissions WHERE profile_id = ?1 AND origin = ?2", params![profile_id, origin])?)
    }

    /// Drops every decision of a profile ("Borrar datos de navegación"). Returns how many.
    pub fn clear(&self, profile_id: &str) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM permissions WHERE profile_id = ?1", [profile_id])?)
    }

    /// Drops every non-remembered decision (call on startup).
    pub fn clear_session_only(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM permissions WHERE remembered = 0", [])?)
    }
}
