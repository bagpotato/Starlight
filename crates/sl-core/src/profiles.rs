//! `profiles` table.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::{Error, Result};
use crate::model::Profile;
use crate::util::{new_id, now_ms};

/// Profile operations. Obtain with [`crate::Store::profiles`].
pub struct Profiles<'a> {
    pub(crate) conn: &'a Connection,
}

fn row_to_profile(r: &Row<'_>) -> rusqlite::Result<Profile> {
    Ok(Profile { id: r.get(0)?, name: r.get(1)?, private: r.get(2)? })
}

impl Profiles<'_> {
    /// Creates a profile. Private profiles never write history.
    pub fn create(&self, name: &str, private: bool) -> Result<Profile> {
        validate_name("profile", name)?;
        let p = Profile { id: new_id(), name: name.to_owned(), private };
        self.conn.execute(
            "INSERT INTO profiles (id, name, private, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![p.id, p.name, p.private, now_ms()],
        )?;
        Ok(p)
    }

    /// Makes sure a profile with this id exists (the UI may have created it in its own state
    /// first): inserts it with `name`/`private` if missing, leaves an existing one untouched.
    /// `id` must be `default` or a safe id (`[A-Za-z0-9._-]{1,128}`). Returns the stored profile.
    pub fn ensure(&self, id: &str, name: &str, private: bool) -> Result<Profile> {
        if let Some(p) = self.get(id)? {
            return Ok(p);
        }
        crate::validate::validate_package_id(id)?;
        validate_name("profile", name)?;
        self.conn.execute(
            "INSERT INTO profiles (id, name, private, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, private, now_ms()],
        )?;
        self.require(id)
    }

    pub fn get(&self, id: &str) -> Result<Option<Profile>> {
        Ok(self
            .conn
            .query_row("SELECT id, name, private FROM profiles WHERE id = ?1", [id], row_to_profile)
            .optional()?)
    }

    /// Like [`Self::get`] but `NotFound` when missing.
    pub fn require(&self, id: &str) -> Result<Profile> {
        self.get(id)?.ok_or_else(|| Error::not_found("profile", id))
    }

    pub fn list(&self) -> Result<Vec<Profile>> {
        let mut st = self.conn.prepare("SELECT id, name, private FROM profiles ORDER BY created_at, name")?;
        let rows = st.query_map([], row_to_profile)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        validate_name("profile", name)?;
        let n = self.conn.execute("UPDATE profiles SET name = ?2 WHERE id = ?1", params![id, name])?;
        if n == 0 {
            return Err(Error::not_found("profile", id));
        }
        Ok(())
    }

    /// Deletes a profile and, by cascade, all its spaces, cards, layouts, history, bookmarks,
    /// downloads, permissions and extensions (used when a private profile is closed).
    /// The default profile cannot be deleted (every `profileId`-less call relies on it).
    pub fn delete(&self, id: &str) -> Result<()> {
        if id == crate::DEFAULT_PROFILE_ID {
            return Err(Error::InvalidInput("the default profile cannot be deleted".into()));
        }
        let tx = self.conn.unchecked_transaction()?;
        // widget_state is keyed by card id without a FK: clean it explicitly.
        tx.execute(
            "DELETE FROM widget_state WHERE instance_id IN (
                SELECT c.id FROM cards c JOIN spaces s ON s.id = c.space_id WHERE s.profile_id = ?1)",
            [id],
        )?;
        let n = tx.execute("DELETE FROM profiles WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(Error::not_found("profile", id));
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether `id` is a private profile (`NotFound` when it does not exist).
    pub(crate) fn is_private(conn: &Connection, id: &str) -> Result<bool> {
        conn.query_row("SELECT private FROM profiles WHERE id = ?1", [id], |r| r.get::<_, bool>(0))
            .optional()?
            .ok_or_else(|| Error::not_found("profile", id))
    }
}

/// Maximum length (in characters) of profile / space names.
pub const MAX_NAME_CHARS: usize = 128;

/// Names must be non-blank, at most [`MAX_NAME_CHARS`] characters and free of control characters.
pub(crate) fn validate_name(what: &str, name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::InvalidInput(format!("{what} name must not be empty")));
    }
    if name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(Error::InvalidInput(format!("{what} name is too long or has control characters")));
    }
    Ok(())
}
