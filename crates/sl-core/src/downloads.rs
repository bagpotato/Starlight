//! `downloads` table with an explicit state machine.
//!
//! ```text
//! inProgress ──► paused ──► inProgress
//!     │  │          │
//!     │  └─► completed (terminal)
//!     ├────► cancelled (terminal) ◄── paused / interrupted
//!     └────► interrupted ──► inProgress (resume/retry)
//! ```

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::util::{new_id, now_ms};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "StoredDownloadState"))]
#[serde(rename_all = "camelCase")]
pub enum DownloadState {
    InProgress,
    Paused,
    Completed,
    Cancelled,
    /// Failed or interrupted (network, disk...). Can be resumed.
    Interrupted,
}

impl DownloadState {
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadState::InProgress => "inProgress",
            DownloadState::Paused => "paused",
            DownloadState::Completed => "completed",
            DownloadState::Cancelled => "cancelled",
            DownloadState::Interrupted => "interrupted",
        }
    }

    fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "inProgress" => DownloadState::InProgress,
            "paused" => DownloadState::Paused,
            "completed" => DownloadState::Completed,
            "cancelled" => DownloadState::Cancelled,
            "interrupted" => DownloadState::Interrupted,
            o => return Err(Error::InvalidInput(format!("unknown download state `{o}`"))),
        })
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, DownloadState::Completed | DownloadState::Cancelled)
    }

    /// Whether `self -> to` is a legal transition.
    pub fn can_transition_to(self, to: DownloadState) -> bool {
        use DownloadState::*;
        matches!(
            (self, to),
            (InProgress, Paused | Completed | Cancelled | Interrupted)
                | (Paused, InProgress | Cancelled | Interrupted)
                | (Interrupted, InProgress | Cancelled)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    pub profile_id: String,
    pub url: String,
    pub file: String,
    pub mime: Option<String>,
    pub received: i64,
    pub total: Option<i64>,
    pub state: DownloadState,
    pub error: Option<String>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

/// Input for [`Downloads::start`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NewDownload {
    /// Engine-provided id; generated if `None`.
    #[serde(default)]
    pub id: Option<String>,
    pub url: String,
    pub file: String,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub total: Option<i64>,
}

/// Download operations. Obtain with [`crate::Store::downloads`].
pub struct Downloads<'a> {
    pub(crate) conn: &'a Connection,
}

const COLS: &str = "id, profile_id, url, file, mime, received, total, state, error, started_at, ended_at";

fn row_to_dl(r: &Row<'_>) -> rusqlite::Result<(Download, String)> {
    let state: String = r.get(7)?;
    Ok((
        Download {
            id: r.get(0)?,
            profile_id: r.get(1)?,
            url: r.get(2)?,
            file: r.get(3)?,
            mime: r.get(4)?,
            received: r.get(5)?,
            total: r.get(6)?,
            state: DownloadState::InProgress,
            error: r.get(8)?,
            started_at: r.get(9)?,
            ended_at: r.get(10)?,
        },
        state,
    ))
}

fn finish((mut d, s): (Download, String)) -> Result<Download> {
    d.state = DownloadState::parse(&s)?;
    Ok(d)
}

fn check_bytes(received: i64, total: Option<i64>) -> Result<()> {
    if received < 0 || total.is_some_and(|t| t < 0) {
        return Err(Error::InvalidInput("download byte counts must be >= 0".into()));
    }
    Ok(())
}

impl Downloads<'_> {
    /// Registers a new download in `inProgress`.
    ///
    /// For a **private** profile nothing is written: the returned [`Download`] only lives in
    /// memory (later `progress`/`transition` calls on it return `NotFound`), so no URL or file
    /// name of a private session ever reaches the database.
    pub fn start(&self, profile_id: &str, input: NewDownload) -> Result<Download> {
        let private = crate::profiles::Profiles::is_private(self.conn, profile_id)?;
        let id = input.id.unwrap_or_else(new_id);
        if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
            return Err(Error::InvalidInput("download id must be 1..=128 printable characters".into()));
        }
        if input.url.len() > crate::model::MAX_URL_LEN || input.url.chars().any(char::is_control) {
            return Err(Error::InvalidInput("download url too long or has control characters".into()));
        }
        if input.file.is_empty() || input.file.len() > crate::validate::MAX_PATH_LEN || input.file.chars().any(char::is_control) {
            return Err(Error::InvalidInput("download file must be 1..=1024 bytes without NUL/control characters".into()));
        }
        if input.mime.as_ref().is_some_and(|m| m.len() > 255) {
            return Err(Error::InvalidInput("download mime too long".into()));
        }
        check_bytes(0, input.total)?;
        if private {
            return Ok(Download {
                id,
                profile_id: profile_id.to_owned(),
                url: input.url,
                file: input.file,
                mime: input.mime,
                received: 0,
                total: input.total,
                state: DownloadState::InProgress,
                error: None,
                started_at: now_ms(),
                ended_at: None,
            });
        }
        self.conn.execute(
            "INSERT INTO downloads (id, profile_id, url, file, mime, received, total, state, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, 'inProgress', ?7)",
            params![id, profile_id, input.url, input.file, input.mime, input.total, now_ms()],
        )?;
        self.require(&id)
    }

    pub fn get(&self, id: &str) -> Result<Option<Download>> {
        self.conn
            .query_row(&format!("SELECT {COLS} FROM downloads WHERE id = ?1"), [id], row_to_dl)
            .optional()?
            .map(finish)
            .transpose()
    }

    pub fn require(&self, id: &str) -> Result<Download> {
        self.get(id)?.ok_or_else(|| Error::not_found("download", id))
    }

    /// Newest first.
    pub fn list(&self, profile_id: &str) -> Result<Vec<Download>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {COLS} FROM downloads WHERE profile_id = ?1 ORDER BY started_at DESC, rowid DESC"))?;
        let rows: Vec<_> = st.query_map([profile_id], row_to_dl)?.collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(finish).collect()
    }

    /// Updates byte counters. Only allowed while `inProgress`.
    /// Byte counts must be `>= 0`.
    pub fn progress(&self, id: &str, received: i64, total: Option<i64>) -> Result<Download> {
        check_bytes(received, total)?;
        let tx = self.conn.unchecked_transaction()?;
        let d = Downloads { conn: &tx }.require(id)?;
        if d.state != DownloadState::InProgress {
            return Err(Error::InvalidTransition { from: d.state.as_str().into(), to: "progress".into() });
        }
        tx.execute(
            "UPDATE downloads SET received = ?2, total = COALESCE(?3, total) WHERE id = ?1",
            params![id, received, total],
        )?;
        tx.commit()?;
        self.require(id)
    }

    /// Moves to `to`, validating the state machine. `error` is stored for `interrupted`.
    pub fn transition(&self, id: &str, to: DownloadState, error: Option<&str>) -> Result<Download> {
        let tx = self.conn.unchecked_transaction()?;
        let d = Downloads { conn: &tx }.require(id)?;
        if !d.state.can_transition_to(to) {
            return Err(Error::InvalidTransition { from: d.state.as_str().into(), to: to.as_str().into() });
        }
        let ended = to.is_terminal().then(now_ms);
        let err = if to == DownloadState::Interrupted { error } else { None };
        tx.execute(
            "UPDATE downloads SET state = ?2, error = ?3, ended_at = ?4,
                 received = CASE WHEN ?2 = 'completed' AND total IS NOT NULL THEN total ELSE received END
             WHERE id = ?1",
            params![id, to.as_str(), err, ended],
        )?;
        tx.commit()?;
        self.require(id)
    }

    /// Marks downloads left `inProgress` or `paused` by a crashed process as `interrupted`. Call on startup.
    pub fn interrupt_stale(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE downloads SET state = 'interrupted', error = 'shutdown' WHERE state IN ('inProgress', 'paused')",
            [],
        )?)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM downloads WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Removes every entry of a profile (in any state) started in `[from, to]` (ms; `None` =
    /// unbounded). Used by "Borrar datos de navegación". Returns how many were removed.
    pub fn clear(&self, profile_id: &str, from: Option<i64>, to: Option<i64>) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM downloads WHERE profile_id = ?1 AND started_at >= ?2 AND started_at <= ?3",
            params![profile_id, from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX)],
        )?)
    }

    /// Removes completed and cancelled entries from the list.
    pub fn clear_finished(&self, profile_id: &str) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM downloads WHERE profile_id = ?1 AND state IN ('completed', 'cancelled')",
            [profile_id],
        )?)
    }
}
