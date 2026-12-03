//! Core types from PLAN.md §5. Serialized in camelCase, exactly as exposed over `store.*`.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Error;
use crate::util::new_id;

/// Card identifier (UUID string).
pub type CardId = String;

/// A browser profile (one WebView2 user-data folder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub private: bool,
}

/// Grid breakpoint: `xl` 12 cols, `lg` 8, `md` 6, `sm` 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Breakpoint {
    Xl,
    Lg,
    Md,
    Sm,
}

impl Breakpoint {
    pub const ALL: [Breakpoint; 4] = [Breakpoint::Xl, Breakpoint::Lg, Breakpoint::Md, Breakpoint::Sm];

    pub fn as_str(self) -> &'static str {
        match self {
            Breakpoint::Xl => "xl",
            Breakpoint::Lg => "lg",
            Breakpoint::Md => "md",
            Breakpoint::Sm => "sm",
        }
    }

    /// Number of grid columns for this breakpoint.
    pub fn columns(self) -> u32 {
        match self {
            Breakpoint::Xl => 12,
            Breakpoint::Lg => 8,
            Breakpoint::Md => 6,
            Breakpoint::Sm => 4,
        }
    }
}

impl fmt::Display for Breakpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Breakpoint {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        match s {
            "xl" => Ok(Breakpoint::Xl),
            "lg" => Ok(Breakpoint::Lg),
            "md" => Ok(Breakpoint::Md),
            "sm" => Ok(Breakpoint::Sm),
            other => Err(Error::InvalidInput(format!("unknown breakpoint `{other}`"))),
        }
    }
}

/// One card's position in a grid, in cells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LayoutItem {
    pub i: CardId,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A space: a canvas of cards with one layout per breakpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub id: String,
    pub profile_id: String,
    pub name: String,
    pub accent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<Value>,
    /// Position among the profile's spaces (0-based). Extension over PLAN §5.
    pub order: i64,
    pub layouts: BTreeMap<Breakpoint, Vec<LayoutItem>>,
}

/// A card on the canvas. Tagged by `kind`: `web` | `widget` | `group`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Card {
    Web {
        id: CardId,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pill: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        muted: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zoom: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suspended: Option<bool>,
    },
    Widget {
        id: CardId,
        widget_id: String,
        #[serde(default)]
        instance_settings: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pill: Option<String>,
    },
    Group {
        id: CardId,
        title: String,
        #[serde(default)]
        child_layout: Vec<LayoutItem>,
    },
}

impl Card {
    /// New web card with a fresh id.
    pub fn web(url: impl Into<String>) -> Self {
        Card::Web { id: new_id(), url: url.into(), title: None, pill: None, muted: None, zoom: None, suspended: None }
    }

    /// New widget card with a fresh id.
    pub fn widget(widget_id: impl Into<String>, instance_settings: Value) -> Self {
        Card::Widget { id: new_id(), widget_id: widget_id.into(), instance_settings, pill: None }
    }

    /// New, empty group card with a fresh id.
    pub fn group(title: impl Into<String>) -> Self {
        Card::Group { id: new_id(), title: title.into(), child_layout: Vec::new() }
    }

    pub fn id(&self) -> &str {
        match self {
            Card::Web { id, .. } | Card::Widget { id, .. } | Card::Group { id, .. } => id,
        }
    }

    pub(crate) fn set_id(&mut self, new: String) {
        match self {
            Card::Web { id, .. } | Card::Widget { id, .. } | Card::Group { id, .. } => *id = new,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Card::Web { .. } => "web",
            Card::Widget { .. } => "widget",
            Card::Group { .. } => "group",
        }
    }
}

/// Validates a layout: positive sizes and unique card ids.
pub(crate) fn validate_layout(items: &[LayoutItem]) -> Result<(), Error> {
    let mut seen = std::collections::HashSet::new();
    for it in items {
        if it.i.is_empty() {
            return Err(Error::InvalidInput("layout item with empty id".into()));
        }
        if it.w == 0 || it.h == 0 {
            return Err(Error::InvalidInput(format!("layout item `{}` has zero size", it.i)));
        }
        if !seen.insert(it.i.as_str()) {
            return Err(Error::InvalidInput(format!("duplicate layout item `{}`", it.i)));
        }
    }
    Ok(())
}

/// Limits applied to every stored card.
pub const MAX_CARD_BYTES: usize = 256 * 1024;
/// Maximum length of a web card URL.
pub const MAX_URL_LEN: usize = 8192;
/// Maximum serialized size of a widget's `instanceSettings`.
pub const MAX_INSTANCE_SETTINGS_BYTES: usize = 64 * 1024;
/// Maximum children of a group card.
pub const MAX_GROUP_CHILDREN: usize = 1024;

fn too_long(s: &str, max: usize) -> bool {
    s.chars().count() > max
}

/// Structural checks on one card (sizes, ids, widget id, group layout). Does not touch the DB.
pub(crate) fn validate_card(card: &Card) -> Result<(), Error> {
    let id = card.id();
    if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
        return Err(Error::InvalidInput("card id must be 1..=128 printable characters".into()));
    }
    if id.starts_with("preview-") {
        return Err(Error::InvalidInput("card id cannot start with `preview-`".into()));
    }
    match card {
        Card::Web { url, title, pill, zoom, .. } => {
            if url.len() > MAX_URL_LEN || !(crate::validate::is_web_url(url) || url == "about:blank") {
                return Err(Error::InvalidInput(format!("card `{id}`: url must be http(s) or about:blank")));
            }
            if title.as_deref().is_some_and(|t| too_long(t, 1024)) || pill.as_deref().is_some_and(|p| too_long(p, 64)) {
                return Err(Error::InvalidInput(format!("card `{id}`: title/pill too long")));
            }
            if zoom.is_some_and(|z| !z.is_finite() || !(0.1..=10.0).contains(&z)) {
                return Err(Error::InvalidInput(format!("card `{id}`: zoom must be 0.1..=10")));
            }
        }
        Card::Widget { widget_id, instance_settings, pill, .. } => {
            crate::validate::validate_package_id(widget_id)?;
            if serde_json::to_string(instance_settings)?.len() > MAX_INSTANCE_SETTINGS_BYTES {
                return Err(Error::InvalidInput(format!("card `{id}`: instanceSettings too large")));
            }
            if pill.as_deref().is_some_and(|p| too_long(p, 64)) {
                return Err(Error::InvalidInput(format!("card `{id}`: pill too long")));
            }
        }
        Card::Group { title, child_layout, .. } => {
            if too_long(title, 1024) {
                return Err(Error::InvalidInput(format!("card `{id}`: title too long")));
            }
            if child_layout.len() > MAX_GROUP_CHILDREN {
                return Err(Error::InvalidInput(format!("group `{id}` has too many children")));
            }
            validate_layout(child_layout)?;
            if child_layout.iter().any(|it| it.i == id) {
                return Err(Error::InvalidInput(format!("group `{id}` contains itself")));
            }
        }
    }
    if serde_json::to_string(card)?.len() > MAX_CARD_BYTES {
        return Err(Error::InvalidInput(format!("card `{id}` is too large")));
    }
    Ok(())
}

/// Children (by id) of a group card; empty for other kinds.
pub(crate) fn group_children(card: &Card) -> impl Iterator<Item = &str> {
    let items: &[LayoutItem] = match card {
        Card::Group { child_layout, .. } => child_layout,
        _ => &[],
    };
    items.iter().map(|it| it.i.as_str())
}

/// Finds a cycle in a `group → children` graph with an iterative DFS (no recursion, so a
/// hostile, very deep graph cannot overflow the stack). Returns a node on the cycle.
pub(crate) fn find_group_cycle<'a>(graph: &std::collections::HashMap<&'a str, Vec<&'a str>>) -> Option<&'a str> {
    use std::collections::HashMap;
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        Active,
        Done,
    }
    let mut marks: HashMap<&str, Mark> = HashMap::with_capacity(graph.len());
    for &start in graph.keys() {
        if marks.contains_key(start) {
            continue;
        }
        // Stack of (node, index of next child to visit).
        let mut stack: Vec<(&str, usize)> = vec![(start, 0)];
        marks.insert(start, Mark::Active);
        while let Some(top) = stack.last_mut() {
            let node = top.0;
            let child = graph.get(node).and_then(|c| c.get(top.1)).copied();
            top.1 += 1;
            match child {
                Some(child) => match marks.get(child) {
                    Some(Mark::Active) => return Some(child),
                    Some(Mark::Done) => {}
                    None => {
                        marks.insert(child, Mark::Active);
                        stack.push((child, 0));
                    }
                },
                None => {
                    marks.insert(node, Mark::Done);
                    stack.pop();
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn card_serializes_camel_case_tagged() {
        let c = Card::Widget { id: "a".into(), widget_id: "clock".into(), instance_settings: json!({"tz":"UTC"}), pill: None };
        assert_eq!(
            serde_json::to_value(&c).unwrap(),
            json!({"kind":"widget","id":"a","widgetId":"clock","instanceSettings":{"tz":"UTC"}})
        );
        let g: Card = serde_json::from_value(json!({"kind":"group","id":"g","title":"G","childLayout":[{"i":"a","x":0,"y":0,"w":2,"h":2}]})).unwrap();
        assert!(matches!(g, Card::Group { ref child_layout, .. } if child_layout.len() == 1));
        let w: Card = serde_json::from_value(json!({"kind":"web","id":"w","url":"https://a.b"})).unwrap();
        assert_eq!(w.kind(), "web");
    }

    #[test]
    fn space_layouts_keyed_by_breakpoint() {
        let mut layouts = BTreeMap::new();
        layouts.insert(Breakpoint::Xl, vec![LayoutItem { i: "a".into(), x: 0, y: 0, w: 6, h: 4 }]);
        let s = Space { id: "s".into(), profile_id: "p".into(), name: "n".into(), accent: "#fff".into(), wallpaper: None, order: 0, layouts };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["profileId"], "p");
        assert_eq!(v["layouts"]["xl"][0]["w"], 6);
    }

    #[test]
    fn group_cycle_detection() {
        use std::collections::HashMap;
        let g = |edges: &[(&'static str, &[&'static str])]| -> HashMap<&'static str, Vec<&'static str>> {
            edges.iter().map(|(k, v)| (*k, v.to_vec())).collect()
        };
        assert_eq!(find_group_cycle(&g(&[("a", &["b", "c"]), ("b", &["c"]), ("c", &[])])), None, "DAG");
        assert!(find_group_cycle(&g(&[("a", &["a"])])).is_some(), "self loop");
        assert!(find_group_cycle(&g(&[("a", &["b"]), ("b", &["a"])])).is_some(), "A→B→A");
        assert!(find_group_cycle(&g(&[("a", &["b"]), ("b", &["c"]), ("c", &["d"]), ("d", &["b"])])).is_some());
        // A very deep chain must not overflow the stack.
        let names: Vec<String> = (0..200_000).map(|i| format!("n{i}")).collect();
        let mut deep: HashMap<&str, Vec<&str>> = HashMap::new();
        for w in names.windows(2) {
            deep.insert(&w[0], vec![&w[1]]);
        }
        assert_eq!(find_group_cycle(&deep), None);
        deep.insert(&names[names.len() - 1], vec![&names[0]]);
        assert!(find_group_cycle(&deep).is_some());
    }

    #[test]
    fn card_validation() {
        assert!(validate_card(&Card::web("https://a.b")).is_ok());
        assert!(validate_card(&Card::web("about:blank")).is_ok());
        assert!(validate_card(&Card::web("javascript:alert(1)")).is_err());
        assert!(validate_card(&Card::web("file:///C:/Windows/win.ini")).is_err());
        assert!(validate_card(&Card::web(" https://a.b")).is_err());
        assert!(validate_card(&Card::web("https://a.b\n")).is_err());
        assert!(validate_card(&Card::Web {
            id: "preview-dev.w".into(),
            url: "https://a.b".into(),
            title: None,
            pill: None,
            muted: None,
            zoom: None,
            suspended: None,
        }).is_err());
        assert!(validate_card(&Card::widget("../x", Value::Null)).is_err());
        assert!(validate_card(&Card::widget("builtin.notes", Value::String("x".repeat(70_000)))).is_err());
        assert!(validate_card(&Card::web(format!("https://a.b/{}", "x".repeat(MAX_URL_LEN)))).is_err());
        let selfish = Card::Group { id: "g".into(), title: "G".into(), child_layout: vec![LayoutItem { i: "g".into(), x: 0, y: 0, w: 1, h: 1 }] };
        assert!(validate_card(&selfish).is_err());
        let mut z = Card::web("https://a.b");
        if let Card::Web { zoom, .. } = &mut z {
            *zoom = Some(f64::NAN);
        }
        assert!(validate_card(&z).is_err());
    }

    #[test]
    fn layout_validation() {
        let ok = vec![LayoutItem { i: "a".into(), x: 0, y: 0, w: 1, h: 1 }];
        assert!(validate_layout(&ok).is_ok());
        let dup = vec![ok[0].clone(), ok[0].clone()];
        assert!(validate_layout(&dup).is_err());
        let zero = vec![LayoutItem { i: "a".into(), x: 0, y: 0, w: 0, h: 1 }];
        assert!(validate_layout(&zero).is_err());
    }
}
