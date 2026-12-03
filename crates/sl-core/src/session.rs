//! `session` table: a single-row snapshot of open spaces and cards, for restore after a crash.
//!
//! Each [`Session::save`] replaces the snapshot in one SQLite statement, so a reader (or a
//! restart after the process is killed) always sees either the previous or the new snapshot.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;
use crate::util::now_ms;

/// Format version of [`SessionSnapshot`].
pub const SESSION_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionCard {
    pub card_id: String,
    /// Last committed URL of a web card (may differ from the card's saved URL).
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// Whether the card was live (not suspended).
    #[serde(default)]
    pub live: bool,
    /// Free-form per-card restore data (scroll, zoom...).
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub extra: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionSpace {
    pub space_id: String,
    #[serde(default)]
    pub focused_card_id: Option<String>,
    #[serde(default)]
    pub cards: Vec<SessionCard>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub active_space_id: Option<String>,
    #[serde(default)]
    pub spaces: Vec<SessionSpace>,
    /// Set by [`Session::save`].
    #[serde(default)]
    pub saved_at: i64,
}

/// Drops non-http(s) URLs, oversized titles and oversized `extra` data.
fn sanitize_card(c: &mut SessionCard) {
    if c.url.as_deref().is_some_and(|u| u.len() > crate::model::MAX_URL_LEN || !crate::validate::is_web_url(u)) {
        c.url = None;
        c.live = false;
    }
    if c.title.as_deref().is_some_and(|t| t.chars().count() > 1024) {
        c.title = None;
    }
    if serde_json::to_string(&c.extra).map_or(true, |j| j.len() > MAX_SESSION_EXTRA_BYTES) {
        c.extra = Value::Null;
    }
}

fn default_version() -> u32 {
    SESSION_VERSION
}

impl Default for SessionSnapshot {
    fn default() -> Self {
        SessionSnapshot { version: SESSION_VERSION, profile_id: None, active_space_id: None, spaces: vec![], saved_at: 0 }
    }
}

/// Session operations. Obtain with [`crate::Store::session`].
pub struct Session<'a> {
    pub(crate) conn: &'a Connection,
}

/// Limits on a saved snapshot.
pub const MAX_SESSION_SPACES: usize = 256;
pub const MAX_SESSION_CARDS_PER_SPACE: usize = 1024;
pub const MAX_SESSION_EXTRA_BYTES: usize = 16 * 1024;

/// `Some(private)` of the profile owning `space_id`, `None` when the space does not exist.
fn space_privacy(conn: &Connection, space_id: &str) -> Result<Option<bool>> {
    Ok(conn
        .query_row(
            "SELECT p.private FROM spaces s JOIN profiles p ON p.id = s.profile_id WHERE s.id = ?1",
            [space_id],
            |r| r.get::<_, bool>(0),
        )
        .optional()?)
}

/// `true` when `profile_id` exists and is not private.
fn public_profile(conn: &Connection, profile_id: &str) -> Result<bool> {
    Ok(conn
        .query_row("SELECT private FROM profiles WHERE id = ?1", [profile_id], |r| r.get::<_, bool>(0))
        .optional()?
        == Some(false))
}

impl Session<'_> {
    /// Atomically replaces the stored snapshot. Returns the `savedAt` timestamp.
    ///
    /// **Private data is never written**: only spaces of existing non-private profiles are kept
    /// (private and unknown spaces are dropped), and a private or unknown `profileId` /
    /// `activeSpaceId` is cleared. Card URLs that are not http(s) are dropped,
    /// per-card `extra` above [`MAX_SESSION_EXTRA_BYTES`] is discarded and the snapshot is capped
    /// at [`MAX_SESSION_SPACES`] spaces × [`MAX_SESSION_CARDS_PER_SPACE`] cards.
    pub fn save(&self, snapshot: &SessionSnapshot) -> Result<i64> {
        let mut s = snapshot.clone();
        s.saved_at = now_ms();
        s.version = SESSION_VERSION;
        let mut spaces = Vec::with_capacity(s.spaces.len().min(MAX_SESSION_SPACES));
        for mut sp in std::mem::take(&mut s.spaces) {
            if spaces.len() >= MAX_SESSION_SPACES {
                break;
            }
            // Allowlist, like load(): only spaces of an existing, non-private profile are
            // written. An unknown space (deleted, or only known to the UI) could belong to a
            // private profile, so it never touches the disk either.
            if space_privacy(self.conn, &sp.space_id)? != Some(false) {
                continue;
            }
            sp.cards.truncate(MAX_SESSION_CARDS_PER_SPACE);
            for c in &mut sp.cards {
                sanitize_card(c);
            }
            spaces.push(sp);
        }
        s.spaces = spaces;
        let profile_is_public = match s.profile_id.as_deref() {
            Some(p) => public_profile(self.conn, p)?,
            None => true,
        };
        if !profile_is_public {
            s.profile_id = None;
        }
        if s.active_space_id.as_ref().is_some_and(|a| !s.spaces.iter().any(|sp| &sp.space_id == a)) {
            s.active_space_id = None;
        }
        self.conn.execute(
            "INSERT INTO session (id, json, saved_at) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET json = excluded.json, saved_at = excluded.saved_at",
            params![serde_json::to_string(&s)?, s.saved_at],
        )?;
        Ok(s.saved_at)
    }

    /// Last saved snapshot, safe to restore: spaces/cards that no longer exist and spaces of
    /// private profiles are dropped, a private or missing `profileId` / `activeSpaceId` is
    /// cleared and card URLs other than http(s) are removed (such cards are not restored live).
    pub fn load(&self) -> Result<Option<SessionSnapshot>> {
        let json: Option<String> =
            self.conn.query_row("SELECT json FROM session WHERE id = 1", [], |r| r.get(0)).optional()?;
        let Some(json) = json else { return Ok(None) };
        let mut s: SessionSnapshot = serde_json::from_str(&json)?;
        let mut spaces = Vec::with_capacity(s.spaces.len());
        for mut sp in std::mem::take(&mut s.spaces) {
            if space_privacy(self.conn, &sp.space_id)? != Some(false) {
                continue;
            }
            let mut cards = Vec::with_capacity(sp.cards.len());
            for mut c in std::mem::take(&mut sp.cards) {
                if self.card_in_space(&c.card_id, &sp.space_id)? {
                    sanitize_card(&mut c);
                    cards.push(c);
                }
            }
            if sp.focused_card_id.as_ref().is_some_and(|f| !cards.iter().any(|c| &c.card_id == f)) {
                sp.focused_card_id = None;
            }
            sp.cards = cards;
            spaces.push(sp);
        }
        s.spaces = spaces;
        let profile_is_public = match s.profile_id.as_deref() {
            Some(p) => public_profile(self.conn, p)?,
            None => true,
        };
        if !profile_is_public {
            s.profile_id = None;
        }
        if s.active_space_id.as_ref().is_some_and(|a| !s.spaces.iter().any(|sp| &sp.space_id == a)) {
            s.active_space_id = None;
        }
        Ok(Some(s))
    }

    fn card_in_space(&self, card_id: &str, space_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM cards WHERE id = ?1 AND space_id = ?2", params![card_id, space_id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn clear(&self) -> Result<()> {
        self.conn.execute("DELETE FROM session", [])?;
        Ok(())
    }
}
