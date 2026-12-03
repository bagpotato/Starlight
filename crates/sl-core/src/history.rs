//! `history` table: visits, text/time queries, range deletion and activity aggregation
//! (the "Actividad" heatmap and time-per-site). Private profiles never write here.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::profiles::Profiles;
use crate::util::{host_of, like_pattern};

/// How a visit started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Transition {
    #[default]
    Link,
    Typed,
    Reload,
    BackForward,
    Redirect,
    FormSubmit,
    Bookmark,
    Generated,
    Other,
}

impl Transition {
    pub fn as_str(self) -> &'static str {
        match self {
            Transition::Link => "link",
            Transition::Typed => "typed",
            Transition::Reload => "reload",
            Transition::BackForward => "backForward",
            Transition::Redirect => "redirect",
            Transition::FormSubmit => "formSubmit",
            Transition::Bookmark => "bookmark",
            Transition::Generated => "generated",
            Transition::Other => "other",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "link" => Transition::Link,
            "typed" => Transition::Typed,
            "reload" => Transition::Reload,
            "backForward" => Transition::BackForward,
            "redirect" => Transition::Redirect,
            "formSubmit" => Transition::FormSubmit,
            "bookmark" => Transition::Bookmark,
            "generated" => Transition::Generated,
            _ => Transition::Other,
        }
    }
}

/// Input for [`History::add`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NewVisit {
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub visit_time: i64,
    #[serde(default)]
    pub transition: Transition,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub profile_id: String,
    pub url: String,
    pub host: String,
    pub title: Option<String>,
    pub visit_time: i64,
    pub transition: Transition,
    /// Foreground time spent on the visit, in ms (see [`History::add_duration`]).
    pub duration_ms: i64,
}

/// Filters for [`History::query`]. Time bounds are `[from, to)` in epoch ms.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HistoryQuery {
    /// Case-insensitive substring of URL or title.
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
    /// Defaults to 100.
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub offset: Option<u32>,
}

/// Visits and time per host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SiteActivity {
    pub host: String,
    pub visits: i64,
    pub total_ms: i64,
    pub last_visit: i64,
}

/// Input for [`History::heatmap`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HeatmapQuery {
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
    /// Restrict to one host (as stored, lowercase).
    #[serde(default)]
    pub host: Option<String>,
    /// Local offset from UTC in minutes, **east positive** (e.g. `+60` for CET, `-300` for EST;
    /// i.e. the negation of JavaScript's `Date#getTimezoneOffset()`), in `-840..=840`.
    /// One fixed offset is applied to the whole range, so visits on the other side of a DST
    /// change land one hour off; callers wanting exact local hours should query per DST period.
    #[serde(default)]
    pub tz_offset_minutes: i32,
}

/// Visit counts per weekday × hour. `counts[0]` is Monday, `counts[d][h]` the hour `h` (local).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ActivityHeatmap {
    #[cfg_attr(feature = "ts", ts(type = "number[][]"))]
    pub counts: [[u32; 24]; 7],
    pub max: u32,
    pub total: u32,
}

/// Upper bound applied to every `limit` (history query, site activity, bookmark search).
pub const MAX_QUERY_LIMIT: u32 = 1000;

/// History operations. Obtain with [`crate::Store::history`].
pub struct History<'a> {
    pub(crate) conn: &'a Connection,
}

// `CAST`: a legacy row whose `duration_ms` overflowed into a REAL still decodes (saturated).
const COLS: &str = "id, profile_id, url, host, title, visit_time, transition, CAST(duration_ms AS INTEGER)";

/// Cap of the foreground time stored for one visit (365 days). Keeps `duration_ms` far from
/// `i64::MAX`, so SQLite never promotes it to REAL.
pub const MAX_VISIT_DURATION_MS: i64 = 365 * 24 * 3600 * 1000;

fn row_to_entry(r: &Row<'_>) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry {
        id: r.get(0)?,
        profile_id: r.get(1)?,
        url: r.get(2)?,
        host: r.get(3)?,
        title: r.get(4)?,
        visit_time: r.get(5)?,
        transition: Transition::parse(&r.get::<_, String>(6)?),
        duration_ms: r.get(7)?,
    })
}

/// Appends `[from, to)` bounds to a WHERE clause.
fn push_range(sql: &mut String, args: &mut Vec<rusqlite::types::Value>, from: Option<i64>, to: Option<i64>) {
    if let Some(f) = from {
        sql.push_str(" AND visit_time >= ?");
        args.push(f.into());
    }
    if let Some(t) = to {
        sql.push_str(" AND visit_time < ?");
        args.push(t.into());
    }
}

const MAX_TITLE_CHARS: usize = 1024;

fn validate_visit(visit: &NewVisit) -> Result<()> {
    if visit.url.is_empty() || visit.url.len() > crate::model::MAX_URL_LEN || visit.url.chars().any(char::is_control) {
        return Err(Error::InvalidInput("history url must be 1..=8192 bytes without control characters".into()));
    }
    if visit.title.as_deref().is_some_and(|t| t.chars().count() > MAX_TITLE_CHARS) {
        return Err(Error::InvalidInput("history title too long".into()));
    }
    Ok(())
}

impl History<'_> {
    /// Records a visit. Returns `None` (and writes nothing) for private profiles.
    pub fn add(&self, profile_id: &str, visit: &NewVisit) -> Result<Option<i64>> {
        if Profiles::is_private(self.conn, profile_id)? {
            return Ok(None);
        }
        validate_visit(visit)?;
        self.conn.execute(
            "INSERT INTO history (profile_id, url, host, title, visit_time, transition) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                profile_id,
                visit.url,
                host_of(&visit.url),
                visit.title,
                visit.visit_time,
                visit.transition.as_str()
            ],
        )?;
        Ok(Some(self.conn.last_insert_rowid()))
    }

    /// Records a batch of visits in a single SQLite transaction. Returns the number of
    /// rows inserted (`0` for private profiles). Rejects the whole batch if any visit fails
    /// validation.
    pub fn add_batch(&self, profile_id: &str, visits: &[NewVisit]) -> Result<usize> {
        if Profiles::is_private(self.conn, profile_id)? || visits.is_empty() {
            return Ok(0);
        }
        for visit in visits {
            validate_visit(visit)?;
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO history (profile_id, url, host, title, visit_time, transition) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for visit in visits {
                stmt.execute(params![
                    profile_id,
                    visit.url,
                    host_of(&visit.url),
                    visit.title,
                    visit.visit_time,
                    visit.transition.as_str()
                ])?;
            }
        }
        tx.commit()?;
        Ok(visits.len())
    }

    /// Adds foreground time to a visit (for time-per-site).
    pub fn add_duration(&self, id: i64, ms: i64) -> Result<()> {
        if ms < 0 {
            return Err(Error::InvalidInput("duration must be >= 0".into()));
        }
        // Both operands are <= MAX_VISIT_DURATION_MS, so the sum cannot overflow; saturate.
        let ms = ms.min(MAX_VISIT_DURATION_MS);
        if self.conn.execute(
            "UPDATE history SET duration_ms = MIN(MIN(CAST(duration_ms AS INTEGER), ?3) + ?2, ?3) WHERE id = ?1",
            params![id, ms, MAX_VISIT_DURATION_MS],
        )? == 0
        {
            return Err(Error::not_found("history entry", id.to_string()));
        }
        Ok(())
    }

    /// Updates the title of a visit (pages often report their title after navigation).
    pub fn set_title(&self, id: i64, title: &str) -> Result<()> {
        if title.chars().count() > MAX_TITLE_CHARS {
            return Err(Error::InvalidInput("history title too long".into()));
        }
        if self.conn.execute("UPDATE history SET title = ?2 WHERE id = ?1", params![id, title])? == 0 {
            return Err(Error::not_found("history entry", id.to_string()));
        }
        Ok(())
    }

    pub fn get(&self, id: i64) -> Result<Option<HistoryEntry>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {COLS} FROM history WHERE id = ?1"), [id], row_to_entry)
            .optional()?)
    }

    /// Newest-first search by text and time range.
    pub fn query(&self, profile_id: &str, q: &HistoryQuery) -> Result<Vec<HistoryEntry>> {
        let mut sql = format!("SELECT {COLS} FROM history WHERE profile_id = ?");
        let mut args: Vec<rusqlite::types::Value> = vec![profile_id.to_owned().into()];
        if let Some(text) = q.text.as_deref().filter(|t| !t.is_empty()) {
            sql.push_str(" AND (url LIKE ? ESCAPE '\\' OR title LIKE ? ESCAPE '\\')");
            let p = like_pattern(text);
            args.push(p.clone().into());
            args.push(p.into());
        }
        push_range(&mut sql, &mut args, q.from, q.to);
        sql.push_str(" ORDER BY visit_time DESC, id DESC LIMIT ? OFFSET ?");
        args.push(i64::from(q.limit.unwrap_or(100).clamp(1, MAX_QUERY_LIMIT)).into());
        args.push(i64::from(q.offset.unwrap_or(0)).into());
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map(rusqlite::params_from_iter(args), row_to_entry)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Deletes visits in `[from, to)`; `None` bounds are open. Returns rows deleted.
    pub fn delete_range(&self, profile_id: &str, from: Option<i64>, to: Option<i64>) -> Result<usize> {
        let mut sql = "DELETE FROM history WHERE profile_id = ?".to_owned();
        let mut args: Vec<rusqlite::types::Value> = vec![profile_id.to_owned().into()];
        push_range(&mut sql, &mut args, from, to);
        Ok(self.conn.execute(&sql, rusqlite::params_from_iter(args))?)
    }

    /// Deletes every visit to an exact URL.
    pub fn delete_url(&self, profile_id: &str, url: &str) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM history WHERE profile_id = ?1 AND url = ?2", params![profile_id, url])?)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM history WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Visits and foreground time per host in `[from, to)`, most-used first.
    pub fn site_activity(
        &self,
        profile_id: &str,
        from: Option<i64>,
        to: Option<i64>,
        limit: u32,
    ) -> Result<Vec<SiteActivity>> {
        let mut sql = "SELECT host, COUNT(*), CAST(MIN(TOTAL(duration_ms), 9.0e18) AS INTEGER), MAX(visit_time) FROM history
                       WHERE profile_id = ? AND host <> ''"
            .to_owned();
        let mut args: Vec<rusqlite::types::Value> = vec![profile_id.to_owned().into()];
        push_range(&mut sql, &mut args, from, to);
        sql.push_str(" GROUP BY host ORDER BY TOTAL(duration_ms) DESC, COUNT(*) DESC, host LIMIT ?");
        args.push(i64::from(limit.clamp(1, MAX_QUERY_LIMIT)).into());
        let mut st = self.conn.prepare(&sql)?;
        let rows = st
            .query_map(rusqlite::params_from_iter(args), |r| {
                Ok(SiteActivity { host: r.get(0)?, visits: r.get(1)?, total_ms: r.get(2)?, last_visit: r.get(3)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Visit counts per local weekday × hour for the "Actividad" heatmap.
    /// `tzOffsetMinutes` outside `-840..=840` is `InvalidInput`; counters saturate.
    pub fn heatmap(&self, profile_id: &str, q: &HeatmapQuery) -> Result<ActivityHeatmap> {
        if !(-840..=840).contains(&q.tz_offset_minutes) {
            return Err(Error::InvalidInput("tzOffsetMinutes must be -840..=840".into()));
        }
        let mut sql = "SELECT visit_time FROM history WHERE profile_id = ?".to_owned();
        let mut args: Vec<rusqlite::types::Value> = vec![profile_id.to_owned().into()];
        if let Some(h) = &q.host {
            sql.push_str(" AND host = ?");
            args.push(h.to_ascii_lowercase().into());
        }
        push_range(&mut sql, &mut args, q.from, q.to);
        let mut st = self.conn.prepare(&sql)?;
        let mut rows = st.query(rusqlite::params_from_iter(args))?;
        let mut counts = [[0u32; 24]; 7];
        let offset = i64::from(q.tz_offset_minutes) * 60_000;
        while let Some(r) = rows.next()? {
            let t: i64 = r.get(0)?;
            let (day, hour) = weekday_hour(t.saturating_add(offset));
            counts[day][hour] = counts[day][hour].saturating_add(1);
        }
        let max = counts.iter().flatten().copied().max().unwrap_or(0);
        let total = counts.iter().flatten().fold(0u32, |a, &c| a.saturating_add(c));
        Ok(ActivityHeatmap { counts, max, total })
    }
}

/// (weekday Monday=0, hour) of an epoch-ms timestamp (already shifted to local time).
fn weekday_hour(ms: i64) -> (usize, usize) {
    const DAY: i64 = 86_400_000;
    let days = ms.div_euclid(DAY);
    let in_day = ms.rem_euclid(DAY);
    // 1970-01-01 was a Thursday (Monday=0 → 3).
    let weekday = (days + 3).rem_euclid(7) as usize;
    (weekday, (in_day / 3_600_000) as usize)
}

#[cfg(test)]
mod tests {
    use super::weekday_hour;

    #[test]
    fn weekday_math() {
        assert_eq!(weekday_hour(0), (3, 0)); // Thu 1970-01-01 00:00
        // 2024-01-01 was a Monday: 1_704_067_200_000 ms
        assert_eq!(weekday_hour(1_704_067_200_000 + 13 * 3_600_000), (0, 13));
        assert_eq!(weekday_hour(-1), (2, 23)); // Wed 1969-12-31 23:59
        // Extremes must not panic.
        let _ = weekday_hour(i64::MIN);
        let _ = weekday_hour(i64::MAX);
    }
}
