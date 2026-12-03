//! Layout export / import as versioned JSON.
//!
//! The bundle holds spaces, cards, per-breakpoint layouts, widget instance state and settings.
//! It **never** contains cookies, sessions, passwords, history, downloads or permissions — the
//! store does not even keep the first three. Import validates the whole bundle first, then
//! inserts everything with fresh ids in one transaction.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cards::{Cards, insert_card};
use crate::error::{Error, Result};
use crate::layouts::Layouts;
use crate::model::{Breakpoint, Card, LayoutItem, find_group_cycle, validate_card, validate_layout};
use crate::settings::{Settings, SettingsStore};
use crate::spaces::{NewSpace, Spaces, insert_space};
use crate::util::{new_id, now_ms};
use crate::validate::is_web_url;
use crate::widgets::{MAX_WIDGET_STATE_KEY_LEN, MAX_WIDGET_STATE_VALUE_BYTES, WidgetState};

/// Current bundle format version.
pub const EXPORT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportSpace {
    pub id: String,
    pub name: String,
    pub accent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<Value>,
    pub order: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportCard {
    pub space_id: String,
    pub card: Card,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportLayout {
    pub space_id: String,
    pub breakpoint: Breakpoint,
    pub items: Vec<LayoutItem>,
}

/// The exported JSON document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportBundle {
    pub version: u32,
    #[serde(default)]
    pub exported_at: i64,
    pub spaces: Vec<ExportSpace>,
    pub cards: Vec<ExportCard>,
    pub layouts: Vec<ExportLayout>,
    /// Widget instance state: card id → key → value.
    #[serde(default)]
    pub widget_settings: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct ImportOptions {
    /// Overwrite the (global) settings with the bundle's. **Default `false`**: a bundle is
    /// untrusted input and must not silently change the browser's settings. Never applied
    /// when importing into a private profile, and `userCss` is never imported.
    pub apply_settings: bool,
}

/// Maximum size of a JSON bundle accepted by [`Transfer::import_json`].
pub const MAX_IMPORT_BYTES: usize = 32 * 1024 * 1024;
/// Maximum spaces in one bundle.
pub const MAX_IMPORT_SPACES: usize = 256;
/// Maximum cards in one bundle.
pub const MAX_IMPORT_CARDS: usize = 10_000;
/// Maximum widget state keys per instance in one bundle.
pub const MAX_IMPORT_STATE_KEYS: usize = 256;

/// Result of an import: old id → new id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub space_ids: BTreeMap<String, String>,
    pub card_ids: BTreeMap<String, String>,
    pub settings_applied: bool,
}

/// Export/import operations. Obtain with [`crate::Store::transfer`].
pub struct Transfer<'a> {
    pub(crate) conn: &'a Connection,
}

impl Transfer<'_> {
    /// Exports the given spaces (all of the profile's when `space_ids` is `None`) plus settings.
    /// Private profiles cannot be exported (`InvalidInput`). Reads run in one transaction so
    /// the bundle is a consistent snapshot.
    pub fn export(&self, profile_id: &str, space_ids: Option<&[String]>) -> Result<ExportBundle> {
        if crate::profiles::Profiles::is_private(self.conn, profile_id)? {
            return Err(Error::InvalidInput("private profiles cannot be exported".into()));
        }
        let tx = self.conn.unchecked_transaction()?;
        let conn: &Connection = &tx;
        let wanted: Option<HashSet<&str>> = space_ids.map(|ids| ids.iter().map(String::as_str).collect());
        let spaces_api = Spaces { conn };
        let cards_api = Cards { conn };
        let state = WidgetState { conn };
        let mut bundle = ExportBundle {
            version: EXPORT_VERSION,
            exported_at: now_ms(),
            spaces: vec![],
            cards: vec![],
            layouts: vec![],
            widget_settings: BTreeMap::new(),
            settings: Some(SettingsStore { conn }.get()?),
        };
        for s in spaces_api.list(profile_id)? {
            if wanted.as_ref().is_some_and(|ids| !ids.contains(s.id.as_str())) {
                continue;
            }
            for c in cards_api.list(&s.id)? {
                if matches!(c, Card::Widget { .. }) {
                    let st = state.all(c.id())?;
                    if !st.is_empty() {
                        bundle.widget_settings.insert(c.id().to_owned(), st);
                    }
                }
                bundle.cards.push(ExportCard { space_id: s.id.clone(), card: c });
            }
            for (bp, items) in &s.layouts {
                bundle.layouts.push(ExportLayout { space_id: s.id.clone(), breakpoint: *bp, items: items.clone() });
            }
            bundle.spaces.push(ExportSpace {
                id: s.id,
                name: s.name,
                accent: s.accent,
                wallpaper: s.wallpaper,
                order: s.order,
            });
        }
        tx.commit()?;
        Ok(bundle)
    }

    /// Exports to a JSON string.
    pub fn export_json(&self, profile_id: &str, space_ids: Option<&[String]>) -> Result<String> {
        Ok(serde_json::to_string_pretty(&self.export(profile_id, space_ids)?)?)
    }

    /// Imports a JSON string (see [`Self::import`]).
    pub fn import_json(&self, profile_id: &str, json: &str, opts: &ImportOptions) -> Result<ImportReport> {
        if json.len() > MAX_IMPORT_BYTES {
            return Err(Error::InvalidImport(format!("bundle larger than {MAX_IMPORT_BYTES} bytes")));
        }
        let bundle: ExportBundle =
            serde_json::from_str(json).map_err(|e| Error::InvalidImport(format!("malformed bundle: {e}")))?;
        self.import(profile_id, &bundle, opts)
    }

    /// Validates `bundle` and adds its spaces to `profile_id` with fresh ids (appended after
    /// existing spaces). Nothing is written if validation fails. Settings are applied only with
    /// `opts.apply_settings`, never into a private profile, and never `userCss` (the current
    /// value is kept).
    pub fn import(&self, profile_id: &str, bundle: &ExportBundle, opts: &ImportOptions) -> Result<ImportReport> {
        validate(bundle)?;
        let private = crate::profiles::Profiles::is_private(self.conn, profile_id)?;

        let mut report = ImportReport::default();
        for s in &bundle.spaces {
            report.space_ids.insert(s.id.clone(), new_id());
        }
        for c in &bundle.cards {
            report.card_ids.insert(c.card.id().to_owned(), new_id());
        }
        let remap_items = |items: &[LayoutItem]| -> Vec<LayoutItem> {
            items.iter().map(|it| LayoutItem { i: report.card_ids[&it.i].clone(), ..it.clone() }).collect()
        };

        let tx = self.conn.unchecked_transaction()?;
        let base: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM spaces WHERE profile_id = ?1",
            [profile_id],
            |r| r.get(0),
        )?;
        let mut ordered: Vec<&ExportSpace> = bundle.spaces.iter().collect();
        ordered.sort_by_key(|s| s.order);
        for (i, s) in ordered.into_iter().enumerate() {
            let input = NewSpace { name: s.name.clone(), accent: Some(s.accent.clone()), wallpaper: s.wallpaper.clone() };
            insert_space(&tx, &report.space_ids[&s.id], profile_id, &input, Some(base + i as i64))?;
        }
        for c in &bundle.cards {
            let mut card = c.card.clone();
            card.set_id(report.card_ids[c.card.id()].clone());
            if let Card::Group { child_layout, .. } = &mut card {
                *child_layout = remap_items(child_layout);
            }
            insert_card(&tx, &report.space_ids[&c.space_id], &card)?;
        }
        let layouts = Layouts { conn: &tx };
        for l in &bundle.layouts {
            layouts.save(&report.space_ids[&l.space_id], l.breakpoint, &remap_items(&l.items))?;
        }
        let state = WidgetState { conn: &tx };
        // Widget state of a private profile never reaches the disk (WidgetState::set refuses it).
        let widget_settings = if private { None } else { Some(&bundle.widget_settings) };
        for (instance, kv) in widget_settings.into_iter().flatten() {
            for (k, v) in kv {
                state.set(&report.card_ids[instance], k, v)?;
            }
        }
        if opts.apply_settings
            && !private
            && let Some(s) = &bundle.settings
        {
            let mut s = s.clone();
            s.user_css = SettingsStore { conn: &tx }.get()?.user_css;
            crate::settings::write_all(&tx, &s)?;
            report.settings_applied = true;
        }
        tx.commit()?;
        Ok(report)
    }
}

fn bad(msg: impl Into<String>) -> Error {
    Error::InvalidImport(msg.into())
}

/// Structural validation of a bundle (no database access). Linear in the bundle size.
///
/// Besides referential integrity it enforces: count limits ([`MAX_IMPORT_SPACES`],
/// [`MAX_IMPORT_CARDS`]...), per-card limits and widget ids, http(s)-only web card URLs, hex
/// accents, group children in the **same space** and an acyclic group graph.
pub fn validate(b: &ExportBundle) -> Result<()> {
    if b.version == 0 || b.version > EXPORT_VERSION {
        return Err(bad(format!("unsupported version {} (supported: 1..={EXPORT_VERSION})", b.version)));
    }
    if b.spaces.len() > MAX_IMPORT_SPACES || b.cards.len() > MAX_IMPORT_CARDS {
        return Err(bad(format!("too many spaces or cards (max {MAX_IMPORT_SPACES} / {MAX_IMPORT_CARDS})")));
    }
    if b.layouts.len() > b.spaces.len() * Breakpoint::ALL.len() || b.widget_settings.len() > b.cards.len() {
        return Err(bad("too many layouts or widget settings"));
    }
    let mut space_ids = HashSet::new();
    for s in &b.spaces {
        if s.id.is_empty() || s.id.len() > 128 || !space_ids.insert(s.id.as_str()) {
            return Err(bad(format!("duplicate or invalid space id `{}`", s.id)));
        }
        crate::profiles::validate_name("space", &s.name).map_err(|e| bad(format!("space `{}`: {e}", s.id)))?;
        crate::spaces::validate_accent(&s.accent).map_err(|e| bad(format!("space `{}`: {e}", s.id)))?;
        let wallpaper_too_big = s.wallpaper.as_ref().is_some_and(|w| {
            serde_json::to_string(w).map_or(true, |j| j.len() > crate::spaces::MAX_WALLPAPER_BYTES)
        });
        if wallpaper_too_big {
            return Err(bad(format!("space `{}`: wallpaper too large", s.id)));
        }
    }
    let mut card_space: HashMap<&str, &str> = HashMap::with_capacity(b.cards.len());
    let mut widget_ids: HashSet<&str> = HashSet::new();
    for c in &b.cards {
        let id = c.card.id();
        if !space_ids.contains(c.space_id.as_str()) {
            return Err(bad(format!("card `{id}` references unknown space `{}`", c.space_id)));
        }
        if id.is_empty() || card_space.insert(id, c.space_id.as_str()).is_some() {
            return Err(bad(format!("duplicate or empty card id `{id}`")));
        }
        validate_card(&c.card).map_err(|e| bad(format!("card `{id}`: {e}")))?;
        match &c.card {
            Card::Web { url, .. } if !is_web_url(url) => {
                return Err(bad(format!("card `{id}`: only http(s) URLs can be imported")));
            }
            Card::Widget { .. } => {
                widget_ids.insert(id);
            }
            _ => {}
        }
    }
    let mut graph: HashMap<&str, Vec<&str>> = HashMap::new();
    for c in &b.cards {
        if let Card::Group { id, child_layout, .. } = &c.card {
            for it in child_layout {
                if card_space.get(it.i.as_str()) != Some(&c.space_id.as_str()) {
                    return Err(bad(format!("group `{id}` references `{}`, not a card of its space", it.i)));
                }
            }
            graph.insert(id.as_str(), child_layout.iter().map(|it| it.i.as_str()).collect());
        }
    }
    if let Some(n) = find_group_cycle(&graph) {
        return Err(bad(format!("group cycle through `{n}`")));
    }
    let mut seen_layouts = HashSet::new();
    for l in &b.layouts {
        if !space_ids.contains(l.space_id.as_str()) {
            return Err(bad(format!("layout references unknown space `{}`", l.space_id)));
        }
        if !seen_layouts.insert((l.space_id.as_str(), l.breakpoint)) {
            return Err(bad(format!("duplicate layout {} for space `{}`", l.breakpoint, l.space_id)));
        }
        validate_layout(&l.items).map_err(|e| bad(format!("layout {} of `{}`: {e}", l.breakpoint, l.space_id)))?;
        if l.items.len() > crate::layouts::MAX_LAYOUT_ITEMS {
            return Err(bad(format!("layout {} of `{}` has too many items", l.breakpoint, l.space_id)));
        }
        let cols = l.breakpoint.columns();
        for it in &l.items {
            if card_space.get(it.i.as_str()) != Some(&l.space_id.as_str()) {
                return Err(bad(format!("layout of `{}` references card `{}` outside the space", l.space_id, it.i)));
            }
            if it.x.checked_add(it.w).is_none_or(|r| r > cols)
                || it.y.checked_add(it.h).is_none_or(|r| r > crate::layouts::MAX_LAYOUT_ROWS)
            {
                return Err(bad(format!("layout item `{}` does not fit the {} grid", it.i, l.breakpoint)));
            }
        }
    }
    for (instance, kv) in &b.widget_settings {
        if !widget_ids.contains(instance.as_str()) {
            return Err(bad(format!("widgetSettings references unknown widget card `{instance}`")));
        }
        if kv.len() > MAX_IMPORT_STATE_KEYS {
            return Err(bad(format!("widgetSettings of `{instance}` has too many keys")));
        }
        for (k, v) in kv {
            let too_big = serde_json::to_string(v).map_or(true, |j| j.len() > MAX_WIDGET_STATE_VALUE_BYTES);
            if k.is_empty() || k.len() > MAX_WIDGET_STATE_KEY_LEN || too_big {
                return Err(bad(format!("widgetSettings of `{instance}`: invalid key or value too large")));
            }
        }
    }
    if let Some(s) = &b.settings {
        s.validate().map_err(|e| bad(format!("settings: {e}")))?;
    }
    Ok(())
}
