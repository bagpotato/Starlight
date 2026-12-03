//! `settings` table: key → JSON, with a typed [`Settings`] view over the known keys.
//!
//! Each field of [`Settings`] is stored under its camelCase name (`theme`, `maxLiveTiles`...).
//! Missing or malformed keys fall back to their default individually.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

/// Grid gap: compact 12 px, comfortable 16 px, spacious 24 px.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

/// Where new cards go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum NewCardPlacement {
    /// To the right of the focused card (PLAN §7).
    #[default]
    AfterFocused,
    End,
    Start,
}

/// Typed user settings with defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub accent: String,
    pub density: Density,
    /// Card corner radius in px, 0–28.
    pub radius: u32,
    /// Shadow intensity, 0.0–1.0.
    pub shadow: f64,
    pub reduce_motion: bool,
    pub max_live_tiles: u32,
    /// URL template; `{searchTerms}` is replaced by the query.
    pub search_engine: String,
    pub new_card_placement: NewCardPlacement,
    pub user_css: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::System,
            accent: crate::spaces::DEFAULT_ACCENT.to_owned(),
            density: Density::Comfortable,
            radius: 18,
            shadow: 0.5,
            reduce_motion: false,
            max_live_tiles: 16,
            search_engine: "https://www.google.com/search?q={searchTerms}".to_owned(),
            new_card_placement: NewCardPlacement::AfterFocused,
            user_css: String::new(),
        }
    }
}

impl Settings {
    /// Range and safety checks:
    /// - `radius` 0–28, `shadow` 0.0–1.0, `maxLiveTiles` 1–64 ([`MAX_LIVE_TILES`]);
    /// - `accent` is a hex colour (`#rgb`, `#rrggbb`...);
    /// - `searchEngine` is an `https://` template whose `{searchTerms}` sits in the path or
    ///   query, never in the scheme/host (rejects `javascript:`, `file:`, `http:`...);
    /// - `userCss` is at most [`MAX_USER_CSS_BYTES`].
    pub fn validate(&self) -> Result<()> {
        if self.radius > 28 {
            return Err(Error::InvalidInput("radius must be 0–28".into()));
        }
        if !self.shadow.is_finite() || !(0.0..=1.0).contains(&self.shadow) {
            return Err(Error::InvalidInput("shadow must be 0.0–1.0".into()));
        }
        if !(1..=MAX_LIVE_TILES).contains(&self.max_live_tiles) {
            return Err(Error::InvalidInput(format!("maxLiveTiles must be 1–{MAX_LIVE_TILES}")));
        }
        if !crate::validate::is_hex_color(&self.accent) {
            return Err(Error::InvalidInput("accent must be a hex colour".into()));
        }
        validate_search_engine(&self.search_engine)?;
        if self.user_css.len() > MAX_USER_CSS_BYTES {
            return Err(Error::InvalidInput("userCss is too large".into()));
        }
        Ok(())
    }

    fn as_object(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(m)) => m,
            _ => unreachable!("Settings serializes to an object"),
        }
    }
}

/// Upper bound of `maxLiveTiles`.
pub const MAX_LIVE_TILES: u32 = 64;
/// Upper bound of any raw setting value (e.g. the UI's `ui.state` blob), in bytes.
pub const MAX_SETTING_BYTES: usize = 8 * 1024 * 1024;
/// Upper bound of `userCss`, in bytes.
pub const MAX_USER_CSS_BYTES: usize = 64 * 1024;

/// `https://host/...{searchTerms}...`: https only, `{searchTerms}` outside the authority.
fn validate_search_engine(t: &str) -> Result<()> {
    let bad = || Error::InvalidInput("searchEngine must be an https:// URL template containing {searchTerms}".into());
    if t.len() > 2048 || !t.contains("{searchTerms}") || t.chars().any(char::is_control) {
        return Err(bad());
    }
    let rest = t.strip_prefix("https://").ok_or_else(bad)?;
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.is_empty() || authority.contains(['{', '}', '@', '\\']) {
        return Err(bad());
    }
    let probe = url::Url::parse(&t.replace("{searchTerms}", "q")).map_err(|_| bad())?;
    if probe.scheme() != "https" || probe.host_str().is_none_or(str::is_empty) {
        return Err(bad());
    }
    Ok(())
}

/// Writes every field without opening a transaction (callers own it).
pub(crate) fn write_all(conn: &Connection, settings: &Settings) -> Result<()> {
    settings.validate()?;
    for (k, v) in settings.as_object() {
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![k, serde_json::to_string(&v)?],
        )?;
    }
    Ok(())
}

/// Settings operations. Obtain with [`crate::Store::settings`].
pub struct SettingsStore<'a> {
    pub(crate) conn: &'a Connection,
}

impl SettingsStore<'_> {
    /// Raw JSON value of any key.
    pub fn get_json(&self, key: &str) -> Result<Option<Value>> {
        let v: Option<String> =
            self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(v.map(|v| serde_json::from_str(&v)).transpose()?)
    }

    /// Stores any key. Known [`Settings`] keys are type- and range-checked.
    pub fn set_json(&self, key: &str, value: &Value) -> Result<()> {
        if key.is_empty() || key.len() > 256 {
            return Err(Error::InvalidInput("setting key must be 1..=256 bytes".into()));
        }
        let json = serde_json::to_string(value)?;
        if json.len() > MAX_SETTING_BYTES {
            return Err(Error::InvalidInput(format!("setting `{key}` is too large")));
        }
        let mut obj = Settings::default().as_object();
        if obj.contains_key(key) {
            obj.insert(key.to_owned(), value.clone());
            let s: Settings = serde_json::from_value(Value::Object(obj))
                .map_err(|e| Error::InvalidInput(format!("setting `{key}`: {e}")))?;
            s.validate()?;
        }
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, json],
        )?;
        Ok(())
    }

    pub fn remove(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Typed settings: stored values over defaults, per key.
    pub fn get(&self) -> Result<Settings> {
        let mut obj = Settings::default().as_object();
        let mut st = self.conn.prepare("SELECT key, value FROM settings")?;
        let rows: Vec<(String, String)> =
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (k, v) in rows {
            if !obj.contains_key(&k) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&v) else { continue };
            let mut candidate = obj.clone();
            candidate.insert(k.clone(), v.clone());
            if serde_json::from_value::<Settings>(Value::Object(candidate)).is_ok_and(|s| s.validate().is_ok()) {
                obj.insert(k, v);
            }
        }
        Ok(serde_json::from_value(Value::Object(obj))?)
    }

    /// Writes every field of `settings` atomically.
    pub fn set(&self, settings: &Settings) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        write_all(&tx, settings)?;
        tx.commit()?;
        Ok(())
    }

    /// Applies a partial JSON object (`{"theme":"dark"}`) atomically and returns the result.
    pub fn update(&self, patch: &Value) -> Result<Settings> {
        let Value::Object(patch) = patch else {
            return Err(Error::InvalidInput("settings patch must be an object".into()));
        };
        let tx = self.conn.unchecked_transaction()?;
        let inner = SettingsStore { conn: &tx };
        let mut obj = inner.get()?.as_object();
        for (k, v) in patch {
            if !obj.contains_key(k) {
                return Err(Error::InvalidInput(format!("unknown setting `{k}`")));
            }
            obj.insert(k.clone(), v.clone());
        }
        let s: Settings =
            serde_json::from_value(Value::Object(obj)).map_err(|e| Error::InvalidInput(e.to_string()))?;
        write_all(&tx, &s)?;
        tx.commit()?;
        Ok(s)
    }
}
