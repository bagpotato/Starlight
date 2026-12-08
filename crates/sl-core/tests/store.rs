//! Integration tests for the public `sl-core` API.

use std::path::PathBuf;

use serde_json::json;
use sl_core::*;

fn mem() -> Store {
    Store::open_in_memory().unwrap()
}

fn temp_db(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sl-core-test-{}-{}", name, uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("starlight.db")
}

fn uuid_like() -> String {
    format!("{}-{:?}", now_ms(), std::thread::current().id()).replace(['(', ')'], "")
}

fn item(i: &str, x: u32, y: u32, w: u32, h: u32) -> LayoutItem {
    LayoutItem { i: i.into(), x, y, w, h }
}

fn space(store: &Store, name: &str) -> Space {
    store.spaces().create(DEFAULT_PROFILE_ID, NewSpace::named(name)).unwrap()
}

// ---------------------------------------------------------------- migrations / open

#[test]
fn open_migrates_from_empty_file_and_reopens() {
    let path = temp_db("migrate");
    {
        let s = Store::open(&path).unwrap();
        assert_eq!(s.schema_version().unwrap(), latest_schema_version());
        assert_eq!(s.profiles().list().unwrap().len(), 1);
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), latest_schema_version());
    assert_eq!(s.profiles().list().unwrap().len(), 1, "migrations must not re-run");
}

// ---------------------------------------------------------------- profiles

#[test]
fn profiles_crud_and_cascade() {
    let s = mem();
    let p = s.profiles().create("Work", false).unwrap();
    assert!(!p.private);
    s.profiles().rename(&p.id, "Trabajo").unwrap();
    assert_eq!(s.profiles().require(&p.id).unwrap().name, "Trabajo");
    let sp = s.spaces().create(&p.id, NewSpace::named("A")).unwrap();
    let card = Card::widget("clock", json!({}));
    s.cards().insert(&sp.id, &card).unwrap();
    s.widget_state().set(card.id(), "k", &json!(1)).unwrap();
    s.history().add(&p.id, &NewVisit { url: "https://a.com".into(), title: None, visit_time: 1, transition: Transition::Typed }).unwrap();

    s.profiles().delete(&p.id).unwrap();
    assert!(s.profiles().get(&p.id).unwrap().is_none());
    assert!(s.spaces().get(&sp.id).unwrap().is_none());
    assert!(s.cards().get(card.id()).unwrap().is_none());
    assert!(s.widget_state().all(card.id()).unwrap().is_empty());
    assert!(matches!(s.profiles().delete(&p.id), Err(Error::NotFound { .. })));
}

#[test]
fn private_profile_never_writes_history() {
    let s = mem();
    let p = s.profiles().create("Incognito", true).unwrap();
    let v = NewVisit { url: "https://secret.example".into(), title: Some("s".into()), visit_time: 5, transition: Transition::Link };
    assert_eq!(s.history().add(&p.id, &v).unwrap(), None);
    assert!(s.history().query(&p.id, &HistoryQuery::default()).unwrap().is_empty());
    let n: usize = s.history().query(DEFAULT_PROFILE_ID, &HistoryQuery::default()).unwrap().len();
    assert_eq!(n, 0);
    // Normal profile still records.
    assert!(s.history().add(DEFAULT_PROFILE_ID, &v).unwrap().is_some());
    // Unknown profile errors.
    assert!(matches!(s.history().add("nope", &v), Err(Error::NotFound { .. })));
}

// ---------------------------------------------------------------- spaces

#[test]
fn spaces_create_update_reorder_delete() {
    let s = mem();
    let a = space(&s, "A");
    let b = s
        .spaces()
        .create(DEFAULT_PROFILE_ID, NewSpace { name: "B".into(), accent: Some("#ff0000".into()), wallpaper: Some(json!({"kind":"mica"})) })
        .unwrap();
    assert_eq!((a.order, b.order), (0, 1));
    assert_eq!(a.accent, "#2F66F5");
    assert_eq!(b.wallpaper, Some(json!({"kind":"mica"})));

    let b2 = s
        .spaces()
        .update(&b.id, SpaceUpdate { name: Some("B2".into()), accent: None, wallpaper: Some(None) })
        .unwrap();
    assert_eq!(b2.name, "B2");
    assert_eq!(b2.accent, "#ff0000");
    assert_eq!(b2.wallpaper, None);

    s.spaces().reorder(DEFAULT_PROFILE_ID, &[b.id.clone(), a.id.clone()]).unwrap();
    let names: Vec<_> = s.spaces().list(DEFAULT_PROFILE_ID).unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["B2", "A"]);
    assert!(s.spaces().reorder(DEFAULT_PROFILE_ID, std::slice::from_ref(&a.id)).is_err());

    assert!(s.spaces().create(DEFAULT_PROFILE_ID, NewSpace::named("  ")).is_err());
    assert!(s.spaces().create("missing", NewSpace::named("x")).is_err());

    s.spaces().delete(&a.id).unwrap();
    assert_eq!(s.spaces().list(DEFAULT_PROFILE_ID).unwrap().len(), 1);
}

#[test]
fn space_update_json_double_option() {
    let u: SpaceUpdate = serde_json::from_value(json!({"wallpaper": null})).unwrap();
    assert_eq!(u.wallpaper, Some(None));
    let u: SpaceUpdate = serde_json::from_value(json!({})).unwrap();
    assert_eq!(u.wallpaper, None);
}

// ---------------------------------------------------------------- cards

#[test]
fn cards_all_kinds_roundtrip() {
    let s = mem();
    let sp = space(&s, "A");
    let web = Card::Web {
        id: "w1".into(),
        url: "https://mail.example".into(),
        title: Some("Mail".into()),
        pill: Some("work".into()),
        muted: Some(true),
        zoom: Some(1.25),
        suspended: Some(false),
    };
    let widget = Card::widget("com.acme.weather", json!({"units":"C"}));
    let group = Card::Group { id: "g1".into(), title: "G".into(), child_layout: vec![item("w1", 0, 0, 3, 3)] };
    for c in [&web, &widget, &group] {
        s.cards().insert(&sp.id, c).unwrap();
    }
    assert_eq!(s.cards().list(&sp.id).unwrap(), vec![web.clone(), widget.clone(), group.clone()]);
    assert!(s.cards().insert(&sp.id, &web).is_err(), "duplicate id");
    assert!(s.cards().insert("nospace", &Card::web("x")).is_err());

    let mut web2 = web.clone();
    if let Card::Web { url, .. } = &mut web2 {
        *url = "https://other.example".into();
    }
    s.cards().update(&web2).unwrap();
    assert_eq!(s.cards().require("w1").unwrap(), web2);
    assert_eq!(s.cards().space_of("w1").unwrap(), sp.id);
    assert!(s.cards().update(&Card::web("x")).is_err());
}

#[test]
fn card_delete_and_move_clean_layouts_and_state() {
    let s = mem();
    let a = space(&s, "A");
    let b = space(&s, "B");
    let c1 = Card::web("https://1");
    let c2 = Card::widget("clock", json!(null));
    s.cards().insert(&a.id, &c1).unwrap();
    s.cards().insert(&a.id, &c2).unwrap();
    s.layouts().save(&a.id, Breakpoint::Xl, &[item(c1.id(), 0, 0, 6, 4), item(c2.id(), 6, 0, 2, 2)]).unwrap();
    s.layouts().save(&a.id, Breakpoint::Sm, &[item(c2.id(), 0, 0, 2, 2)]).unwrap();
    s.widget_state().set(c2.id(), "x", &json!("y")).unwrap();

    s.cards().move_to_space(c1.id(), &b.id).unwrap();
    assert_eq!(s.cards().space_of(c1.id()).unwrap(), b.id);
    let xl = s.layouts().get(&a.id, Breakpoint::Xl).unwrap().unwrap();
    assert_eq!(xl.items.len(), 1);
    assert_eq!(xl.version, 2);
    assert_eq!(s.layouts().get(&a.id, Breakpoint::Sm).unwrap().unwrap().version, 1, "untouched breakpoint");

    s.cards().delete(c2.id()).unwrap();
    assert!(s.cards().get(c2.id()).unwrap().is_none());
    assert!(s.widget_state().all(c2.id()).unwrap().is_empty());
    assert!(s.layouts().get(&a.id, Breakpoint::Sm).unwrap().unwrap().items.is_empty());
}

// ---------------------------------------------------------------- layouts

#[test]
fn layouts_are_isolated_per_breakpoint() {
    let s = mem();
    let sp = space(&s, "A");
    let c = Card::web("https://x");
    s.cards().insert(&sp.id, &c).unwrap();

    assert_eq!(s.layouts().save(&sp.id, Breakpoint::Xl, &[item(c.id(), 0, 0, 6, 4)]).unwrap(), 1);
    assert_eq!(s.layouts().save(&sp.id, Breakpoint::Md, &[item(c.id(), 0, 0, 6, 3)]).unwrap(), 1);
    // Save xl several times; md must not change.
    for x in 1..=3 {
        s.layouts().save(&sp.id, Breakpoint::Xl, &[item(c.id(), x, 0, 6, 4)]).unwrap();
    }
    let xl = s.layouts().get(&sp.id, Breakpoint::Xl).unwrap().unwrap();
    let md = s.layouts().get(&sp.id, Breakpoint::Md).unwrap().unwrap();
    assert_eq!((xl.version, xl.items[0].x), (4, 3));
    assert_eq!((md.version, md.items[0].h), (1, 3));
    assert!(s.layouts().get(&sp.id, Breakpoint::Lg).unwrap().is_none());

    let space = s.spaces().require(&sp.id).unwrap();
    assert_eq!(space.layouts.len(), 2);
    assert_eq!(space.layouts[&Breakpoint::Md][0].w, 6);

    // Optimistic concurrency.
    assert_eq!(s.layouts().save_if_version(&sp.id, Breakpoint::Xl, &[], 3).unwrap(), None);
    assert_eq!(s.layouts().save_if_version(&sp.id, Breakpoint::Xl, &[], 4).unwrap(), Some(5));
    assert_eq!(s.layouts().save_if_version(&sp.id, Breakpoint::Lg, &[], 0).unwrap(), Some(1));

    // Validation and unknown space.
    assert!(matches!(s.layouts().save(&sp.id, Breakpoint::Sm, &[item("a", 0, 0, 0, 1)]), Err(Error::InvalidInput(_))));
    assert!(matches!(s.layouts().save("nope", Breakpoint::Sm, &[]), Err(Error::NotFound { .. })));

    s.layouts().delete(&sp.id, Breakpoint::Md).unwrap();
    assert!(s.layouts().get(&sp.id, Breakpoint::Md).unwrap().is_none());
    assert!(s.layouts().get(&sp.id, Breakpoint::Xl).unwrap().is_some());
}

// ---------------------------------------------------------------- history

const MONDAY_2024: i64 = 1_704_067_200_000; // 2024-01-01T00:00:00Z
const HOUR: i64 = 3_600_000;

fn visit(url: &str, title: &str, t: i64) -> NewVisit {
    NewVisit { url: url.into(), title: Some(title.into()), visit_time: t, transition: Transition::Link }
}

#[test]
fn history_query_text_and_range() {
    let s = mem();
    let h = s.history();
    let p = DEFAULT_PROFILE_ID;
    h.add(p, &visit("https://rust-lang.org/learn", "Learn Rust", 100)).unwrap();
    h.add(p, &visit("https://example.com/100%_off", "Sale", 200)).unwrap();
    let id = h.add(p, &visit("https://docs.rs/serde", "serde", 300)).unwrap().unwrap();

    let all = h.query(p, &HistoryQuery::default()).unwrap();
    assert_eq!(all.iter().map(|e| e.visit_time).collect::<Vec<_>>(), [300, 200, 100]);
    assert_eq!(all[0].host, "docs.rs");

    let rust = h.query(p, &HistoryQuery { text: Some("RUST".into()), ..Default::default() }).unwrap();
    assert_eq!(rust.len(), 1);
    let pct = h.query(p, &HistoryQuery { text: Some("%_".into()), ..Default::default() }).unwrap();
    assert_eq!(pct.len(), 1, "LIKE wildcards are escaped");
    let range = h.query(p, &HistoryQuery { from: Some(150), to: Some(300), ..Default::default() }).unwrap();
    assert_eq!(range.len(), 1);
    let page = h.query(p, &HistoryQuery { limit: Some(1), offset: Some(1), ..Default::default() }).unwrap();
    assert_eq!(page[0].visit_time, 200);

    h.set_title(id, "Serde docs").unwrap();
    h.add_duration(id, 1500).unwrap();
    let e = h.get(id).unwrap().unwrap();
    assert_eq!((e.title.as_deref(), e.duration_ms), (Some("Serde docs"), 1500));
    assert!(h.add_duration(9999, 1).is_err());

    assert_eq!(h.delete_range(p, Some(150), None).unwrap(), 2);
    assert_eq!(h.query(p, &HistoryQuery::default()).unwrap().len(), 1);
    assert_eq!(h.delete_url(p, "https://rust-lang.org/learn").unwrap(), 1);
}

#[test]
fn history_site_activity_and_heatmap() {
    let s = mem();
    let h = s.history();
    let p = DEFAULT_PROFILE_ID;
    // Monday 09:xx UTC x2 on a.com, Tuesday 22:00 on b.com.
    let v1 = h.add(p, &visit("https://a.com/1", "a", MONDAY_2024 + 9 * HOUR)).unwrap().unwrap();
    let v2 = h.add(p, &visit("https://A.com/2", "a", MONDAY_2024 + 9 * HOUR + 60_000)).unwrap().unwrap();
    let v3 = h.add(p, &visit("https://b.com/", "b", MONDAY_2024 + 24 * HOUR + 22 * HOUR)).unwrap().unwrap();
    h.add_duration(v1, 1000).unwrap();
    h.add_duration(v2, 2000).unwrap();
    h.add_duration(v3, 10_000).unwrap();

    let sites = h.site_activity(p, None, None, 10).unwrap();
    assert_eq!(sites.len(), 2);
    assert_eq!((sites[0].host.as_str(), sites[0].total_ms, sites[0].visits), ("b.com", 10_000, 1));
    assert_eq!((sites[1].host.as_str(), sites[1].total_ms, sites[1].visits), ("a.com", 3000, 2));

    let hm = h.heatmap(p, &HeatmapQuery::default()).unwrap();
    assert_eq!(hm.counts[0][9], 2);
    assert_eq!(hm.counts[1][22], 1);
    assert_eq!((hm.total, hm.max), (3, 2));

    // +3h local offset shifts Tuesday 22:00 UTC into Wednesday 01:00.
    let hm = h.heatmap(p, &HeatmapQuery { tz_offset_minutes: 180, ..Default::default() }).unwrap();
    assert_eq!(hm.counts[2][1], 1);
    assert_eq!(hm.counts[0][12], 2);

    let only_a = h.heatmap(p, &HeatmapQuery { host: Some("a.com".into()), ..Default::default() }).unwrap();
    assert_eq!(only_a.total, 2);
    let ranged = h.heatmap(p, &HeatmapQuery { from: Some(MONDAY_2024 + 12 * HOUR), ..Default::default() }).unwrap();
    assert_eq!(ranged.total, 1);
    let v = serde_json::to_value(&hm).unwrap();
    assert_eq!(v["counts"].as_array().unwrap().len(), 7);
}

// ---------------------------------------------------------------- bookmarks

#[test]
fn bookmarks_tree_move_delete() {
    let s = mem();
    let b = s.bookmarks();
    let p = DEFAULT_PROFILE_ID;
    let bar = b.create_folder(p, None, "Bar", None).unwrap();
    let dev = b.create_folder(p, Some(&bar.id), "Dev", None).unwrap();
    let rs = b.create_bookmark(p, Some(&dev.id), "Rust", "https://rust-lang.org", None).unwrap();
    let gh = b.create_bookmark(p, Some(&bar.id), "GitHub", "https://github.com", Some(0)).unwrap();
    assert_eq!(gh.position, 0);
    assert_eq!(b.require(&dev.id).unwrap().position, 1);

    let tree = b.tree(p).unwrap();
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].children.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["GitHub", "Dev"]);
    assert_eq!(tree[0].children[1].children[0].url.as_deref(), Some("https://rust-lang.org"));

    // Cycle prevention and non-folder parents.
    assert!(b.move_to(&bar.id, Some(&dev.id), None).is_err());
    assert!(b.create_bookmark(p, Some(&rs.id), "x", "https://x", None).is_err());
    assert!(b.create_bookmark(p, None, "x", "", None).is_err());

    // Move Rust to root front.
    b.move_to(&rs.id, None, Some(0)).unwrap();
    let root: Vec<_> = b.children(p, None).unwrap().into_iter().map(|n| n.title).collect();
    assert_eq!(root, ["Rust", "Bar"]);
    assert!(b.children(p, Some(&dev.id)).unwrap().is_empty());

    // Reorder within the same parent keeps positions dense.
    b.move_to(&gh.id, Some(&bar.id), None).unwrap();
    let kids = b.children(p, Some(&bar.id)).unwrap();
    assert_eq!(kids.iter().map(|n| (n.title.as_str(), n.position)).collect::<Vec<_>>(), [("Dev", 0), ("GitHub", 1)]);

    b.update(&rs.id, "Rust Lang", Some("https://www.rust-lang.org")).unwrap();
    assert_eq!(b.require(&rs.id).unwrap().url.as_deref(), Some("https://www.rust-lang.org"));
    assert!(b.update(&bar.id, "x", Some("https://nope")).is_err());
    assert_eq!(b.search(p, "rust", 10).unwrap().len(), 1);

    b.delete(&bar.id).unwrap();
    assert!(b.get(&dev.id).unwrap().is_none(), "folder delete cascades");
    assert_eq!(b.require(&rs.id).unwrap().position, 0);
}

#[test]
fn bookmarks_import_is_atomic() {
    let s = mem();
    let b = s.bookmarks();
    let p = DEFAULT_PROFILE_ID;
    let items: Vec<BookmarkImport> = serde_json::from_value(json!([
        {"kind":"folder","title":"Imported from Chrome","children":[
            {"kind":"bookmark","title":"A","url":"https://a","addedAt":42},
            {"kind":"folder","title":"Sub","children":[{"kind":"bookmark","title":"B","url":"https://b"}]}
        ]}
    ]))
    .unwrap();
    assert_eq!(b.import(p, None, &items).unwrap(), 4);
    let tree = b.tree(p).unwrap();
    assert_eq!(tree[0].children[0].created_at, 42);
    assert_eq!(tree[0].children[1].children[0].title, "B");

    let bad = vec![
        BookmarkImport::Bookmark { title: "ok".into(), url: "https://ok".into(), added_at: None },
        BookmarkImport::Bookmark { title: "bad".into(), url: String::new(), added_at: None },
    ];
    assert!(b.import(p, None, &bad).is_err());
    assert_eq!(b.children(p, None).unwrap().len(), 1, "failed import writes nothing");
}

// ---------------------------------------------------------------- downloads

#[test]
fn downloads_state_machine() {
    let s = mem();
    let d = s.downloads();
    let p = DEFAULT_PROFILE_ID;
    let dl = d
        .start(p, NewDownload { id: Some("e1".into()), url: "https://x/f.zip".into(), file: "C:/f.zip".into(), mime: None, total: Some(100) })
        .unwrap();
    assert_eq!(dl.state, DownloadState::InProgress);
    assert_eq!(d.progress("e1", 40, None).unwrap().received, 40);

    d.transition("e1", DownloadState::Paused, None).unwrap();
    assert!(matches!(d.progress("e1", 50, None), Err(Error::InvalidTransition { .. })));
    d.transition("e1", DownloadState::InProgress, None).unwrap();
    let i = d.transition("e1", DownloadState::Interrupted, Some("network")).unwrap();
    assert_eq!(i.error.as_deref(), Some("network"));
    d.transition("e1", DownloadState::InProgress, None).unwrap();
    let done = d.transition("e1", DownloadState::Completed, None).unwrap();
    assert_eq!((done.received, done.error, done.ended_at.is_some()), (100, None, true));
    // Terminal.
    for to in [DownloadState::InProgress, DownloadState::Paused, DownloadState::Cancelled] {
        assert!(matches!(d.transition("e1", to, None), Err(Error::InvalidTransition { .. })));
    }

    let other = d.start(p, NewDownload { url: "https://y".into(), file: "y".into(), ..Default::default() }).unwrap();
    assert_eq!(d.interrupt_stale().unwrap(), 1);
    assert_eq!(d.require(&other.id).unwrap().state, DownloadState::Interrupted);
    d.transition(&other.id, DownloadState::Cancelled, None).unwrap();
    assert_eq!(d.list(p).unwrap().len(), 2);
    assert_eq!(d.clear_finished(p).unwrap(), 2);
    assert!(d.list(p).unwrap().is_empty());
    assert!(d.require("e1").is_err());
}

// ---------------------------------------------------------------- permissions

#[test]
fn permissions_per_origin_and_kind() {
    let s = mem();
    let pm = s.permissions();
    let p = DEFAULT_PROFILE_ID;
    let o = "https://meet.example";
    assert_eq!(pm.decision(p, o, "camera").unwrap(), PermissionDecision::Ask);
    pm.set(p, o, "camera", PermissionDecision::Allow, true).unwrap();
    pm.set(p, o, "microphone", PermissionDecision::Deny, false).unwrap();
    pm.set(p, "https://other", "geolocation", PermissionDecision::Allow, true).unwrap();
    assert_eq!(pm.decision(p, o, "camera").unwrap(), PermissionDecision::Allow);
    assert_eq!(pm.list_origin(p, o).unwrap().len(), 2);

    // Upsert.
    let upd = pm.set(p, o, "camera", PermissionDecision::Deny, true).unwrap();
    assert_eq!(upd.decision, PermissionDecision::Deny);
    assert_eq!(pm.list(p).unwrap().len(), 3);

    assert_eq!(pm.clear_session_only().unwrap(), 1);
    assert!(pm.get(p, o, "microphone").unwrap().is_none());
    pm.remove(p, o, "camera").unwrap();
    assert_eq!(pm.clear_origin(p, "https://other").unwrap(), 1);
    assert!(pm.list(p).unwrap().is_empty());
    assert!(pm.set(p, "", "camera", PermissionDecision::Allow, true).is_err());
    let v = serde_json::to_value(pm.set(p, o, "notifications", PermissionDecision::Allow, true).unwrap()).unwrap();
    assert_eq!(v["decision"], "allow");
    assert_eq!(v["profileId"], p);
}

// ---------------------------------------------------------------- widgets

#[test]
fn widget_packages_install_upgrade_enable() {
    let s = mem();
    let w = s.widget_packages();
    let manifest = json!({
        "id": "com.acme.weather", "name": "Tiempo", "version": "1.2.0", "apiVersion": 1,
        "entry": "dist/index.js", "permissions": ["storage"]
    });
    let pkg = w.install(&manifest, &abs("widgets/weather")).unwrap();
    assert!(pkg.enabled);
    assert_eq!(pkg.manifest["entry"], "dist/index.js");
    w.set_enabled(&pkg.id, false).unwrap();

    let mut m2 = manifest.clone();
    m2["version"] = json!("1.3.0");
    let up = w.install(&m2, &abs("widgets/weather-1.3")).unwrap();
    assert_eq!((up.version.as_str(), up.enabled), ("1.3.0", false), "upgrade keeps enabled flag");
    assert_eq!(w.list().unwrap().len(), 1);

    assert!(w.install(&json!({"id":"x","name":"x","version":"1"}), "p").is_err(), "apiVersion required");
    assert!(w.install(&json!({"name":"x","version":"1","apiVersion":1}), "p").is_err());

    w.uninstall(&pkg.id).unwrap();
    assert!(w.get(&pkg.id).unwrap().is_none());
    assert!(w.uninstall(&pkg.id).is_err());
}

#[test]
fn widget_state_kv() {
    let s = mem();
    let st = s.widget_state();
    assert!(st.get("inst", "k").unwrap().is_none());
    st.set("inst", "k", &json!({"a": [1, 2]})).unwrap();
    st.set("inst", "k", &json!("v2")).unwrap();
    st.set("inst", "other", &json!(3)).unwrap();
    assert_eq!(st.get("inst", "k").unwrap(), Some(json!("v2")));
    assert_eq!(st.all("inst").unwrap().len(), 2);
    st.delete("inst", "other").unwrap();
    assert_eq!(st.clear("inst").unwrap(), 1);
}

// ---------------------------------------------------------------- extensions

#[test]
fn extensions_per_profile() {
    let s = mem();
    let e = s.extensions();
    let p = DEFAULT_PROFILE_ID;
    e.add(p, "ext1", "uBlock", &abs("ext/ublock")).unwrap();
    e.add(p, "ext1", "uBlock Origin", &abs("ext/ublock2")).unwrap();
    let list = e.list(p).unwrap();
    assert_eq!((list.len(), list[0].name.as_str()), (1, "uBlock Origin"));
    e.set_enabled(p, "ext1", false).unwrap();
    assert!(!e.list(p).unwrap()[0].enabled);
    assert!(e.set_enabled(p, "nope", true).is_err());
    e.remove(p, "ext1").unwrap();
    assert!(e.list(p).unwrap().is_empty());
}

// ---------------------------------------------------------------- settings

#[test]
fn settings_defaults_typed_and_raw() {
    let s = mem();
    let st = s.settings();
    let d = st.get().unwrap();
    assert_eq!(d, Settings::default());
    assert_eq!(d.max_live_tiles, 16);
    assert_eq!(d.radius, 18);
    let v = serde_json::to_value(&d).unwrap();
    for k in ["theme", "accent", "density", "radius", "shadow", "reduceMotion", "maxLiveTiles", "searchEngine", "newCardPlacement", "userCss"] {
        assert!(v.get(k).is_some(), "missing {k}");
    }

    st.set_json("theme", &json!("dark")).unwrap();
    assert_eq!(st.get().unwrap().theme, Theme::Dark);
    assert!(st.set_json("theme", &json!("neon")).is_err());
    assert!(st.set_json("radius", &json!(40)).is_err());
    st.set_json("shortcuts", &json!({"palette": "Ctrl+K"})).unwrap(); // free-form key
    assert_eq!(st.get_json("shortcuts").unwrap(), Some(json!({"palette": "Ctrl+K"})));

    let upd = st.update(&json!({"density": "compact", "userCss": "body{}", "maxLiveTiles": 8})).unwrap();
    assert_eq!((upd.density, upd.max_live_tiles, upd.theme), (Density::Compact, 8, Theme::Dark));
    assert!(st.update(&json!({"bogus": 1})).is_err());
    assert!(st.update(&json!({"maxLiveTiles": 0})).is_err());
    assert_eq!(st.get().unwrap().max_live_tiles, 8, "failed update writes nothing");

    let mut full = st.get().unwrap();
    full.new_card_placement = NewCardPlacement::End;
    full.reduce_motion = true;
    st.set(&full).unwrap();
    assert_eq!(st.get().unwrap(), full);

    st.remove("theme").unwrap();
    assert_eq!(st.get().unwrap().theme, Theme::System);
}

// ---------------------------------------------------------------- session

fn snapshot(space: &Space, cards: &[&Card]) -> SessionSnapshot {
    SessionSnapshot {
        profile_id: Some(DEFAULT_PROFILE_ID.into()),
        active_space_id: Some(space.id.clone()),
        spaces: vec![SessionSpace {
            space_id: space.id.clone(),
            focused_card_id: cards.first().map(|c| c.id().to_owned()),
            cards: cards
                .iter()
                .map(|c| SessionCard { card_id: c.id().into(), url: Some("https://now".into()), title: None, live: true, extra: json!({"scrollY": 120}) })
                .collect(),
        }],
        ..Default::default()
    }
}

#[test]
fn session_restores_after_process_kill() {
    let path = temp_db("session");
    let (space_id, card_id) = {
        let s = Store::open(&path).unwrap();
        let sp = space(&s, "Main");
        let c = Card::web("https://a");
        s.cards().insert(&sp.id, &c).unwrap();
        s.layouts().save(&sp.id, Breakpoint::Lg, &[item(c.id(), 0, 0, 6, 4)]).unwrap();
        s.session().save(&snapshot(&sp, &[&c])).unwrap();
        // Overwrite once more: only the newest snapshot must survive.
        let mut snap = snapshot(&sp, &[&c]);
        snap.spaces[0].cards[0].title = Some("latest".into());
        s.session().save(&snap).unwrap();
        // Simulate a killed process: no destructor, no checkpoint, no close.
        std::mem::forget(s);
        (sp.id, c.id().to_owned())
    };
    let s = Store::open(&path).unwrap();
    let snap = s.session().load().unwrap().expect("session survives");
    assert_eq!(snap.active_space_id.as_deref(), Some(space_id.as_str()));
    assert_eq!(snap.spaces[0].cards[0].card_id, card_id);
    assert_eq!(snap.spaces[0].cards[0].title.as_deref(), Some("latest"));
    assert_eq!(snap.spaces[0].cards[0].extra["scrollY"], 120);
    assert!(snap.saved_at > 0);
    assert_eq!(s.layouts().get(&space_id, Breakpoint::Lg).unwrap().unwrap().items[0].i, card_id);
}

#[test]
fn session_load_drops_stale_references() {
    let s = mem();
    assert!(s.session().load().unwrap().is_none());
    let sp = space(&s, "A");
    let gone = space(&s, "Gone");
    let c1 = Card::web("https://1");
    let c2 = Card::web("https://2");
    s.cards().insert(&sp.id, &c1).unwrap();
    s.cards().insert(&sp.id, &c2).unwrap();
    let mut snap = snapshot(&sp, &[&c2, &c1]);
    snap.spaces.push(SessionSpace { space_id: gone.id.clone(), focused_card_id: None, cards: vec![] });
    snap.active_space_id = Some(gone.id.clone());
    s.session().save(&snap).unwrap();

    s.cards().delete(c2.id()).unwrap();
    s.spaces().delete(&gone.id).unwrap();
    let r = s.session().load().unwrap().unwrap();
    assert_eq!(r.spaces.len(), 1);
    assert_eq!(r.spaces[0].cards.len(), 1);
    assert_eq!(r.spaces[0].focused_card_id, None);
    assert_eq!(r.active_space_id, None);
    s.session().clear().unwrap();
    assert!(s.session().load().unwrap().is_none());
}

// ---------------------------------------------------------------- export / import

fn populated() -> (Store, Space) {
    let s = mem();
    let sp = s
        .spaces()
        .create(DEFAULT_PROFILE_ID, NewSpace { name: "Dash".into(), accent: Some("#123456".into()), wallpaper: Some(json!({"image":"sky.png"})) })
        .unwrap();
    let web = Card::web("https://mail");
    let widget = Card::widget("builtin.notes", json!({"color":"yellow"}));
    let group = Card::Group { id: "grp".into(), title: "G".into(), child_layout: vec![item(web.id(), 0, 0, 3, 3)] };
    for c in [&web, &widget, &group] {
        s.cards().insert(&sp.id, c).unwrap();
    }
    s.layouts().save(&sp.id, Breakpoint::Xl, &[item(web.id(), 0, 0, 6, 4), item(widget.id(), 6, 0, 2, 2), item("grp", 8, 0, 4, 4)]).unwrap();
    s.layouts().save(&sp.id, Breakpoint::Sm, &[item(widget.id(), 0, 0, 2, 2)]).unwrap();
    s.widget_state().set(widget.id(), "text", &json!("hola")).unwrap();
    s.settings().set_json("theme", &json!("dark")).unwrap();
    // Data that must never be exported.
    s.history().add(DEFAULT_PROFILE_ID, &visit("https://secret", "s", 1)).unwrap();
    s.permissions().set(DEFAULT_PROFILE_ID, "https://x", "camera", PermissionDecision::Allow, true).unwrap();
    (s, sp)
}

#[test]
fn export_import_roundtrip_remaps_ids() {
    let (src, sp) = populated();
    let json = src.transfer().export_json(DEFAULT_PROFILE_ID, None).unwrap();
    assert!(!json.contains("secret") && !json.contains("camera"), "no history/permissions in export");
    for forbidden in ["cookie", "password"] {
        assert!(!json.to_lowercase().contains(forbidden));
    }
    let bundle: ExportBundle = serde_json::from_str(&json).unwrap();
    assert_eq!(bundle.version, EXPORT_VERSION);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    for k in ["version", "spaces", "cards", "layouts", "widgetSettings", "settings"] {
        assert!(v.get(k).is_some(), "bundle missing {k}");
    }

    // Import into a fresh store, into a new profile, without settings.
    let dst = mem();
    let existing = space(&dst, "Existing");
    let report = dst.transfer().import_json(DEFAULT_PROFILE_ID, &json, &ImportOptions { apply_settings: false }).unwrap();
    assert!(!report.settings_applied);
    assert_eq!(dst.settings().get().unwrap().theme, Theme::System);
    let new_space_id = &report.space_ids[&sp.id];
    assert_ne!(new_space_id, &sp.id);
    let spaces = dst.spaces().list(DEFAULT_PROFILE_ID).unwrap();
    assert_eq!(spaces.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Existing", "Dash"]);
    let imported = dst.spaces().require(new_space_id).unwrap();
    assert_eq!((imported.accent.as_str(), imported.order), ("#123456", existing.order + 1));
    assert_eq!(imported.wallpaper, Some(json!({"image":"sky.png"})));

    // Same structure modulo ids.
    let src_space = src.spaces().require(&sp.id).unwrap();
    assert_eq!(imported.layouts.len(), src_space.layouts.len());
    for (bp, items) in &src_space.layouts {
        let mapped: Vec<_> = items.iter().map(|it| LayoutItem { i: report.card_ids[&it.i].clone(), ..it.clone() }).collect();
        assert_eq!(&imported.layouts[bp], &mapped);
    }
    let cards = dst.cards().list(new_space_id).unwrap();
    assert_eq!(cards.len(), 3);
    let grp = dst.cards().require(&report.card_ids["grp"]).unwrap();
    match grp {
        Card::Group { child_layout, .. } => assert_eq!(child_layout[0].i, report.card_ids[src.cards().list(&sp.id).unwrap()[0].id()]),
        _ => panic!("expected group"),
    }
    let widget_old = bundle.widget_settings.keys().next().unwrap();
    assert_eq!(dst.widget_state().get(&report.card_ids[widget_old], "text").unwrap(), Some(json!("hola")));
    assert!(dst.history().query(DEFAULT_PROFILE_ID, &HistoryQuery::default()).unwrap().is_empty());

    // Re-export of the imported space equals the original modulo ids.
    let again = dst.transfer().export(DEFAULT_PROFILE_ID, Some(std::slice::from_ref(new_space_id))).unwrap();
    assert_eq!(again.spaces.len(), 1);
    assert_eq!(again.cards.len(), bundle.cards.len());
    assert_eq!(again.layouts.len(), bundle.layouts.len());

    // Importing twice works (fresh ids each time); settings only when explicitly requested.
    let r0 = dst.transfer().import(DEFAULT_PROFILE_ID, &bundle, &ImportOptions::default()).unwrap();
    assert!(!r0.settings_applied, "apply_settings defaults to false");
    assert_eq!(dst.settings().get().unwrap().theme, Theme::System);
    let r2 = dst.transfer().import(DEFAULT_PROFILE_ID, &bundle, &ImportOptions { apply_settings: true }).unwrap();
    assert!(r2.settings_applied);
    assert_eq!(dst.settings().get().unwrap().theme, Theme::Dark);
    assert_ne!(r2.space_ids[&sp.id], report.space_ids[&sp.id]);
    assert_eq!(dst.spaces().list(DEFAULT_PROFILE_ID).unwrap().len(), 4);
}

#[test]
fn import_rejects_invalid_bundles_without_writing() {
    let (src, _) = populated();
    let good = src.transfer().export(DEFAULT_PROFILE_ID, None).unwrap();
    let dst = mem();
    let opts = ImportOptions::default();

    let mut b = good.clone();
    b.version = 99;
    assert!(matches!(dst.transfer().import(DEFAULT_PROFILE_ID, &b, &opts), Err(Error::InvalidImport(_))));

    let mut b = good.clone();
    b.cards[0].space_id = "unknown".into();
    assert!(matches!(dst.transfer().import(DEFAULT_PROFILE_ID, &b, &opts), Err(Error::InvalidImport(_))));

    let mut b = good.clone();
    b.layouts[0].items.push(item("ghost", 0, 0, 1, 1));
    assert!(matches!(dst.transfer().import(DEFAULT_PROFILE_ID, &b, &opts), Err(Error::InvalidImport(_))));

    let mut b = good.clone();
    b.widget_settings.insert("ghost".into(), Default::default());
    assert!(dst.transfer().import(DEFAULT_PROFILE_ID, &b, &opts).is_err());

    let mut b = good.clone();
    let dup = b.cards[0].clone();
    b.cards.push(dup);
    assert!(dst.transfer().import(DEFAULT_PROFILE_ID, &b, &opts).is_err());

    let mut b = good.clone();
    if let Some(s) = &mut b.settings {
        s.radius = 99;
    }
    assert!(dst.transfer().import(DEFAULT_PROFILE_ID, &b, &opts).is_err());

    assert!(matches!(dst.transfer().import_json(DEFAULT_PROFILE_ID, "{not json", &opts), Err(Error::InvalidImport(_))));
    assert!(dst.transfer().import("ghost-profile", &good, &opts).is_err());

    assert!(dst.spaces().list(DEFAULT_PROFILE_ID).unwrap().is_empty(), "nothing written");
    assert_eq!(dst.settings().get().unwrap(), Settings::default());
}

#[test]
fn errors_have_stable_codes() {
    let s = mem();
    let e = s.spaces().update("missing", SpaceUpdate::default()).unwrap_err();
    assert_eq!(e.code(), "notFound");
    assert_eq!(Error::InvalidImport("x".into()).code(), "invalidImport");
}

/// An absolute path valid on the platform running the tests (`C:/x` or `/x`).
fn abs(rel: &str) -> String {
    if cfg!(windows) { format!("C:/{rel}") } else { format!("/{rel}") }
}
