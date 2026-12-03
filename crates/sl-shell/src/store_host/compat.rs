//! `store.exportBundle` / `store.importBundle` (compat names used by the UI) over
//! the UI's persisted blob (`ui.state`), audit C7.
//!
//! Today the UI keeps its spaces, cards and layouts in the `ui.state` blob (same
//! shapes as sl-core: `Space` + `layouts`, `cards: Record<id, Card>`), while
//! `sl-core`'s relational tables stay empty. So:
//! * export builds an sl-core [`ExportBundle`] from the blob (private profiles'
//!   spaces are never exported; settings are the core subset of the UI settings);
//! * import validates the bundle with sl-core itself (by importing it into a
//!   throw-away in-memory store, which also assigns fresh ids) and then appends
//!   the spaces/cards/layouts to the blob. Settings are never applied (C2).
//!
//! Without a blob both fall back to the relational `Transfer` API.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value, json};
use sl_core::{DEFAULT_PROFILE_ID, EXPORT_VERSION, ExportBundle, ImportOptions, ImportReport, Store};
use sl_ipc::RpcError;
use sl_ipc::store::UI_STATE_KEY;

fn invalid(msg: &str) -> RpcError {
    RpcError::new("invalidInput", msg)
}

fn blob(s: &Store) -> Result<Option<Map<String, Value>>, RpcError> {
    Ok(match s.settings().get_json(UI_STATE_KEY)? {
        Some(Value::Object(m)) if m.get("spaces").is_some_and(Value::is_array) => Some(m),
        _ => None,
    })
}

/// Profile ids that are private, from the blob and from the database.
fn private_profiles(s: &Store, b: &Map<String, Value>) -> HashSet<String> {
    let mut out: HashSet<String> = b
        .get("profiles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|p| p.get("private").and_then(Value::as_bool) == Some(true))
        .filter_map(|p| p.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    if let Ok(list) = s.profiles().list() {
        out.extend(list.into_iter().filter(|p| p.private).map(|p| p.id));
    }
    out
}

/// Card ids reachable from some spaces' layouts (top-level items, then group children).
fn cards_of(spaces: &[Value], cards: &Map<String, Value>) -> HashSet<String> {
    let mut out: HashSet<String> = HashSet::new();
    let mut stack: Vec<String> = Vec::new();
    for sp in spaces {
        for items in sp.get("layouts").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
            for it in items.as_array().into_iter().flatten() {
                if let Some(i) = it.get("i").and_then(Value::as_str) {
                    stack.push(i.to_owned());
                }
            }
        }
    }
    while let Some(id) = stack.pop() {
        if out.len() > 100_000 || !out.insert(id.clone()) {
            continue;
        }
        for it in cards.get(&id).and_then(|c| c.get("childLayout")).and_then(Value::as_array).into_iter().flatten() {
            if let Some(i) = it.get("i").and_then(Value::as_str) {
                stack.push(i.to_owned());
            }
        }
    }
    out
}

/// What may be written of the UI blob: spaces of private profiles (per the blob or the
/// database), the cards only they reach, and the private profiles themselves are removed, and
/// `activeSpaceId` never points at a private space. Private spaces are never saved to disk.
pub fn strip_private(s: &Store, mut state: Value) -> Value {
    let Some(b) = state.as_object_mut() else { return state };
    if !b.get("spaces").is_some_and(Value::is_array) {
        return state;
    }
    let private = private_profiles(s, b);
    let is_private = |sp: &Value| {
        private.contains(sp.get("profileId").and_then(Value::as_str).unwrap_or(DEFAULT_PROFILE_ID))
    };
    let spaces: Vec<Value> = b.get("spaces").and_then(Value::as_array).cloned().unwrap_or_default();
    if !spaces.iter().any(is_private) && private.is_empty() {
        return state;
    }
    let (keep, gone): (Vec<Value>, Vec<Value>) = spaces.into_iter().partition(|sp| !is_private(sp));
    let empty = Map::new();
    let cards = b.get("cards").and_then(Value::as_object).unwrap_or(&empty);
    let kept = cards_of(&keep, cards);
    let doomed: Vec<String> = cards_of(&gone, cards).into_iter().filter(|id| !kept.contains(id)).collect();
    if let Some(cards) = b.get_mut("cards").and_then(Value::as_object_mut) {
        for id in &doomed {
            cards.remove(id);
        }
    }
    let active_ok = b
        .get("activeSpaceId")
        .and_then(Value::as_str)
        .is_some_and(|a| keep.iter().any(|sp| sp.get("id").and_then(Value::as_str) == Some(a)));
    if !active_ok {
        let first = keep.first().and_then(|sp| sp.get("id")).cloned().unwrap_or(Value::Null);
        b.insert("activeSpaceId".into(), first);
    }
    b.insert("spaces".into(), Value::Array(keep));
    if let Some(profiles) = b.get_mut("profiles").and_then(Value::as_array_mut) {
        profiles.retain(|p| p.get("private").and_then(Value::as_bool) != Some(true));
    }
    state
}

/// Builds an export bundle from the blob (or the relational tables if none).
pub fn export_bundle(s: &Store) -> Result<ExportBundle, RpcError> {
    let Some(b) = blob(s)? else {
        return Ok(s.transfer().export(DEFAULT_PROFILE_ID, None)?);
    };
    let private = private_profiles(s, &b);
    let empty = Map::new();
    let cards = b.get("cards").and_then(Value::as_object).unwrap_or(&empty);
    let spaces: Vec<&Map<String, Value>> = b
        .get("spaces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .filter(|sp| {
            let profile = sp.get("profileId").and_then(Value::as_str).unwrap_or(DEFAULT_PROFILE_ID);
            !private.contains(profile)
        })
        .collect();

    // Card -> space: top-level layout items first, then group children (iteratively).
    let mut owner: HashMap<String, String> = HashMap::new();
    for sp in &spaces {
        let Some(sid) = sp.get("id").and_then(Value::as_str) else { continue };
        for items in sp.get("layouts").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
            for it in items.as_array().into_iter().flatten() {
                if let Some(i) = it.get("i").and_then(Value::as_str)
                    && cards.contains_key(i)
                {
                    owner.entry(i.to_owned()).or_insert_with(|| sid.to_owned());
                }
            }
        }
    }
    let mut changed = true;
    let mut rounds = 0;
    while changed && rounds < 64 {
        changed = false;
        rounds += 1;
        let snapshot: Vec<(String, String)> = owner.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (gid, sid) in snapshot {
            let children = cards.get(&gid).and_then(|c| c.get("childLayout")).and_then(Value::as_array);
            for it in children.into_iter().flatten() {
                if let Some(i) = it.get("i").and_then(Value::as_str)
                    && cards.contains_key(i)
                    && !owner.contains_key(i)
                {
                    owner.insert(i.to_owned(), sid.clone());
                    changed = true;
                }
            }
        }
    }

    let mut out_spaces = Vec::new();
    let mut out_layouts = Vec::new();
    for sp in &spaces {
        let Some(sid) = sp.get("id").and_then(Value::as_str) else { continue };
        let mut space = json!({
            "id": sid,
            "name": sp.get("name").cloned().unwrap_or(json!("")),
            "accent": sp.get("accent").cloned().unwrap_or(json!("#3B82F6")),
            "order": sp.get("order").cloned().unwrap_or(json!(0)),
        });
        if let Some(w) = sp.get("wallpaper").filter(|w| !w.is_null()) {
            space["wallpaper"] = w.clone();
        }
        out_spaces.push(space);
        for (bp, items) in sp.get("layouts").and_then(Value::as_object).into_iter().flatten() {
            let items: Vec<Value> = items
                .as_array()
                .into_iter()
                .flatten()
                .filter(|it| it.get("i").and_then(Value::as_str).is_some_and(|i| owner.get(i).map(String::as_str) == Some(sid)))
                .cloned()
                .collect();
            out_layouts.push(json!({ "spaceId": sid, "breakpoint": bp, "items": items }));
        }
    }
    let mut out_cards = Vec::new();
    let mut widget_settings = BTreeMap::new();
    for (id, sid) in &owner {
        let Some(mut card) = cards.get(id).cloned() else { continue };
        if let Some(children) = card.get_mut("childLayout").and_then(Value::as_array_mut) {
            children.retain(|it| it.get("i").and_then(Value::as_str).is_some_and(|i| owner.get(i) == Some(sid)));
        }
        if card.get("kind").and_then(Value::as_str) == Some("widget")
            && let Ok(kv) = s.widget_state().all(id)
            && !kv.is_empty()
        {
            widget_settings.insert(id.clone(), kv);
        }
        out_cards.push(json!({ "spaceId": sid, "card": card }));
    }
    let mut bundle = json!({
        "version": EXPORT_VERSION,
        "exportedAt": sl_core::now_ms(),
        "spaces": out_spaces,
        "cards": out_cards,
        "layouts": out_layouts,
        "widgetSettings": widget_settings,
    });
    if let Some(settings) = b.get("settings").and_then(|v| serde_json::from_value::<sl_core::Settings>(v.clone()).ok()) {
        bundle["settings"] = serde_json::to_value(settings).unwrap_or(Value::Null);
    }
    let parsed = |v: Value| serde_json::from_value::<ExportBundle>(v).map_err(|_| invalid("el estado de la UI no se puede exportar"));
    let with_settings = parsed(bundle.clone())?;
    // The bundle must pass sl-core's own validation (checked on a throw-away store).
    if check(&with_settings).is_ok() {
        return Ok(with_settings);
    }
    bundle.as_object_mut().map(|m| m.remove("settings"));
    let without = parsed(bundle)?;
    check(&without)?;
    Ok(without)
}

fn check(b: &ExportBundle) -> Result<ImportReport, RpcError> {
    let mem = Store::open_in_memory()?;
    Ok(mem.transfer().import(DEFAULT_PROFILE_ID, b, &ImportOptions::default())?)
}

/// Imports a bundle into the blob (or the relational tables if none). Settings
/// are never applied; every id is fresh.
pub fn import_bundle(s: &Store, bundle: &ExportBundle) -> Result<ImportReport, RpcError> {
    let options = ImportOptions::default(); // apply_settings: false (C2)
    debug_assert!(!options.apply_settings);
    let Some(mut b) = blob(s)? else {
        return Ok(s.transfer().import(DEFAULT_PROFILE_ID, bundle, &options)?);
    };
    // Validation + id remapping by sl-core itself.
    let mem = Store::open_in_memory()?;
    let report = mem.transfer().import(DEFAULT_PROFILE_ID, bundle, &options)?;
    let fresh = mem.transfer().export(DEFAULT_PROFILE_ID, None)?;
    let fresh = serde_json::to_value(&fresh).map_err(|_| invalid("paquete no válido"))?;

    let base = b
        .get("spaces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|sp| sp.get("order").and_then(Value::as_i64))
        .max()
        .map_or(0, |m| m + 1);
    let mut layouts: HashMap<String, Map<String, Value>> = HashMap::new();
    for l in fresh["layouts"].as_array().into_iter().flatten() {
        if let (Some(sid), Some(bp)) = (l["spaceId"].as_str(), l["breakpoint"].as_str()) {
            layouts.entry(sid.to_owned()).or_default().insert(bp.to_owned(), l["items"].clone());
        }
    }
    let mut new_spaces: Vec<Value> = fresh["spaces"].as_array().cloned().unwrap_or_default();
    new_spaces.sort_by_key(|sp| sp["order"].as_i64().unwrap_or(0));
    let spaces = b.get_mut("spaces").and_then(Value::as_array_mut).ok_or_else(|| invalid("estado de la UI no válido"))?;
    for (i, sp) in new_spaces.iter().enumerate() {
        let sid = sp["id"].as_str().unwrap_or_default().to_owned();
        let mut space = json!({
            "id": sid,
            "profileId": DEFAULT_PROFILE_ID,
            "name": sp["name"],
            "accent": sp["accent"],
            "order": base + i as i64,
            "layouts": Value::Object(layouts.remove(&sid).unwrap_or_default()),
        });
        if !sp["wallpaper"].is_null() {
            space["wallpaper"] = sp["wallpaper"].clone();
        }
        spaces.push(space);
    }
    let cards = b.entry("cards").or_insert_with(|| Value::Object(Map::new()));
    let cards = cards.as_object_mut().ok_or_else(|| invalid("estado de la UI no válido"))?;
    for c in fresh["cards"].as_array().into_iter().flatten() {
        if let Some(id) = c["card"]["id"].as_str() {
            cards.insert(id.to_owned(), c["card"].clone());
        }
    }
    for (instance, kv) in fresh["widgetSettings"].as_object().into_iter().flatten() {
        for (k, v) in kv.as_object().into_iter().flatten() {
            if let Err(e) = s.widget_state().set(instance, k, v) {
                tracing::warn!(instance, "importación de ajustes de widget: {e}");
            }
        }
    }
    s.settings().set_json(UI_STATE_KEY, &Value::Object(b))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui_blob() -> Value {
        json!({
            "version": 1,
            "profiles": [{"id":"default","name":"Personal","private":false},{"id":"priv","name":"P","private":true}],
            "activeSpaceId": "s1",
            "spaces": [
                {"id":"s1","profileId":"default","name":"Trabajo","accent":"#3B82F6","order":0,
                 "layouts":{"xl":[{"i":"c1","x":0,"y":0,"w":4,"h":3},{"i":"g1","x":4,"y":0,"w":4,"h":3}]}},
                {"id":"sp","profileId":"priv","name":"Secreto","accent":"#000000","order":1,
                 "layouts":{"xl":[{"i":"c2","x":0,"y":0,"w":4,"h":3}]}}
            ],
            "cards": {
                "c1": {"kind":"web","id":"c1","url":"https://example.com"},
                "c2": {"kind":"web","id":"c2","url":"https://secret.example"},
                "c3": {"kind":"web","id":"c3","url":"https://child.example"},
                "g1": {"kind":"group","id":"g1","title":"G","childLayout":[{"i":"c3","x":0,"y":0,"w":2,"h":2},{"i":"zz","x":2,"y":0,"w":2,"h":2}]}
            },
            "settings": {"theme":"system","userCss":""}
        })
    }

    #[test]
    fn export_from_blob_skips_private_spaces() {
        let s = Store::open_in_memory().unwrap();
        s.settings().set_json(UI_STATE_KEY, &ui_blob()).unwrap();
        let b = export_bundle(&s).unwrap();
        assert_eq!(b.spaces.len(), 1);
        assert_eq!(b.spaces[0].name, "Trabajo");
        let ids: HashSet<&str> = b.cards.iter().map(|c| c.card.id()).collect();
        assert_eq!(ids, HashSet::from(["c1", "g1", "c3"]));
        let text = serde_json::to_string(&b).unwrap();
        assert!(!text.contains("secret.example"), "{text}");
    }

    #[test]
    fn import_into_blob_appends_with_fresh_ids() {
        let s = Store::open_in_memory().unwrap();
        s.settings().set_json(UI_STATE_KEY, &ui_blob()).unwrap();
        let bundle = export_bundle(&s).unwrap();
        let report = import_bundle(&s, &bundle).unwrap();
        assert!(!report.settings_applied);
        let after = s.settings().get_json(UI_STATE_KEY).unwrap().unwrap();
        let spaces = after["spaces"].as_array().unwrap();
        assert_eq!(spaces.len(), 3);
        let new = &spaces[2];
        assert_ne!(new["id"], "s1");
        assert_eq!(new["profileId"], DEFAULT_PROFILE_ID);
        assert_eq!(new["order"], 2);
        let items = new["layouts"]["xl"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        for it in items {
            let id = it["i"].as_str().unwrap();
            assert!(after["cards"][id].is_object(), "card {id} present");
            assert!(!["c1", "g1"].contains(&id), "fresh id");
        }
        assert_eq!(after["cards"].as_object().unwrap().len(), 4 + 3);
    }

    #[test]
    fn without_blob_falls_back_to_relational() {
        let s = Store::open_in_memory().unwrap();
        let b = export_bundle(&s).unwrap();
        assert!(b.spaces.is_empty());
        import_bundle(&s, &b).unwrap();
    }

    #[test]
    fn private_spaces_never_reach_the_disk() {
        let s = Store::open_in_memory().unwrap();
        let mut blob = ui_blob();
        blob["activeSpaceId"] = json!("sp");
        let out = strip_private(&s, blob);
        let text = out.to_string();
        assert!(!text.contains("secret.example"), "{text}");
        assert!(!text.contains("Secreto"));
        assert_eq!(out["spaces"].as_array().unwrap().len(), 1);
        assert_eq!(out["activeSpaceId"], "s1", "never restores into a private space");
        assert!(out["profiles"].as_array().unwrap().iter().all(|p| p["private"] != true));
        assert!(out["cards"]["c3"].is_object(), "group children of normal spaces stay");
        // End to end through `store.saveState` → `store.loadState`.
        let roots = crate::store_host::Roots::default();
        let save = sl_ipc::StoreMethod::parse("store.saveState", json!({ "state": ui_blob() })).unwrap();
        crate::store_host::rpc_with(&s, save, &roots).unwrap();
        let load = sl_ipc::StoreMethod::parse("store.loadState", json!({})).unwrap();
        let saved = crate::store_host::rpc_with(&s, load, &roots).unwrap();
        assert!(!saved.to_string().contains("secret.example"));
        assert!(!saved.to_string().contains("\"priv\""));
        // And it is not exported either.
        let b = export_bundle(&s).unwrap();
        assert!(!serde_json::to_string(&b).unwrap().contains("secret.example"));
        // A blob without private spaces is written untouched.
        let plain = json!({"spaces":[{"id":"a","profileId":"default","layouts":{}}],"cards":{},"activeSpaceId":"a"});
        assert_eq!(strip_private(&s, plain.clone()), plain);
    }
}
