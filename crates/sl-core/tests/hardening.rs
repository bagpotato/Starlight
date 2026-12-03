//! Regression tests for the cold-audit hardening of `sl-core` (C1, C2, S7, S8, S11, L2, L3 and
//! the medium/low findings).

use std::path::PathBuf;

use serde_json::json;
use sl_core::*;

fn mem() -> Store {
    Store::open_in_memory().unwrap()
}

fn item(i: &str, x: u32, y: u32, w: u32, h: u32) -> LayoutItem {
    LayoutItem { i: i.into(), x, y, w, h }
}

fn space_in(s: &Store, profile: &str, name: &str) -> Space {
    s.spaces().create(profile, NewSpace::named(name)).unwrap()
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sl-core-hard-{tag}-{}", uuid_like()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn uuid_like() -> String {
    format!("{}-{:?}", now_ms(), std::thread::current().id()).replace(['(', ')'], "")
}

// ------------------------------------------------------------------ C1: private profiles

#[test]
fn private_profile_downloads_are_not_persisted() {
    let s = mem();
    let p = s.profiles().create("Incognito", true).unwrap();
    let d = s
        .downloads()
        .start(&p.id, NewDownload { id: Some("dl-1".into()), url: "https://x/f.zip".into(), file: "C:\\f.zip".into(), ..Default::default() })
        .unwrap();
    assert_eq!((d.id.as_str(), d.state), ("dl-1", DownloadState::InProgress));
    assert!(s.downloads().get("dl-1").unwrap().is_none());
    assert!(s.downloads().list(&p.id).unwrap().is_empty());
}

#[test]
fn private_profile_permissions_are_not_persisted() {
    let s = mem();
    let p = s.profiles().create("Incognito", true).unwrap();
    let perm = s.permissions().set(&p.id, "https://meet.example", "camera", PermissionDecision::Allow, true).unwrap();
    assert_eq!(perm.decision, PermissionDecision::Allow);
    assert!(s.permissions().list(&p.id).unwrap().is_empty());
    assert_eq!(s.permissions().decision(&p.id, "https://meet.example", "camera").unwrap(), PermissionDecision::Ask);
}

#[test]
fn private_profile_history_is_not_persisted() {
    let s = mem();
    let p = s.profiles().create("Incognito", true).unwrap();
    let v = NewVisit { url: "https://secret".into(), title: None, visit_time: 1, transition: Transition::Typed };
    assert_eq!(s.history().add(&p.id, &v).unwrap(), None);
    assert!(s.history().query(&p.id, &HistoryQuery::default()).unwrap().is_empty());
}

#[test]
fn private_profile_cannot_be_exported_and_import_never_applies_settings() {
    let s = mem();
    let p = s.profiles().create("Incognito", true).unwrap();
    space_in(&s, &p.id, "Secret");
    assert!(matches!(s.transfer().export(&p.id, None), Err(Error::InvalidInput(_))));
    assert!(s.transfer().export_json(&p.id, None).is_err());

    let src = mem();
    space_in(&src, DEFAULT_PROFILE_ID, "A");
    src.settings().set_json("theme", &json!("dark")).unwrap();
    let bundle = src.transfer().export(DEFAULT_PROFILE_ID, None).unwrap();
    let r = s.transfer().import(&p.id, &bundle, &ImportOptions { apply_settings: true }).unwrap();
    assert!(!r.settings_applied, "global settings never come in through a private profile");
    assert_eq!(s.settings().get().unwrap().theme, Theme::System);
}

#[test]
fn private_profile_session_is_not_persisted() {
    let s = mem();
    let p = s.profiles().create("Incognito", true).unwrap();
    let private_space = space_in(&s, &p.id, "Secret");
    let public_space = space_in(&s, DEFAULT_PROFILE_ID, "Work");
    let pc = Card::web("https://secret.example");
    let wc = Card::web("https://work.example");
    s.cards().insert(&private_space.id, &pc).unwrap();
    s.cards().insert(&public_space.id, &wc).unwrap();
    let card = |c: &Card| SessionCard { card_id: c.id().into(), url: Some("https://secret.example/x".into()), title: None, live: true, extra: json!(null) };
    let snap = SessionSnapshot {
        profile_id: Some(p.id.clone()),
        active_space_id: Some(private_space.id.clone()),
        spaces: vec![
            SessionSpace { space_id: private_space.id.clone(), focused_card_id: Some(pc.id().into()), cards: vec![card(&pc)] },
            SessionSpace { space_id: public_space.id.clone(), focused_card_id: None, cards: vec![card(&wc)] },
        ],
        ..Default::default()
    };
    s.session().save(&snap).unwrap();
    let loaded = s.session().load().unwrap().unwrap();
    assert_eq!(loaded.profile_id, None, "private profile id dropped");
    assert_eq!(loaded.active_space_id, None, "private active space dropped");
    assert_eq!(loaded.spaces.len(), 1);
    assert_eq!(loaded.spaces[0].space_id, public_space.id);
    let raw = serde_json::to_string(&loaded).unwrap();
    assert!(!raw.contains(&private_space.id) && !raw.contains(&p.id));
}

#[test]
fn session_load_filters_non_web_urls_and_private_spaces() {
    let s = mem();
    let sp = space_in(&s, DEFAULT_PROFILE_ID, "A");
    let c = Card::web("https://ok");
    s.cards().insert(&sp.id, &c).unwrap();
    for (url, kept) in [("javascript:alert(1)", false), ("file:///C:/Windows", false), ("edge://settings", false), ("https://ok/x", true)] {
        let snap = SessionSnapshot {
            spaces: vec![SessionSpace {
                space_id: sp.id.clone(),
                focused_card_id: None,
                cards: vec![SessionCard { card_id: c.id().into(), url: Some(url.into()), title: None, live: true, extra: json!(null) }],
            }],
            ..Default::default()
        };
        s.session().save(&snap).unwrap();
        let got = s.session().load().unwrap().unwrap();
        let card = &got.spaces[0].cards[0];
        assert_eq!(card.url.is_some(), kept, "{url}");
        assert_eq!(card.live, kept, "{url}");
    }
    // A space that became private (e.g. profile flag) is never restored.
    let p = s.profiles().create("P", true).unwrap();
    let ps = space_in(&s, &p.id, "S");
    let snap = SessionSnapshot { spaces: vec![SessionSpace { space_id: ps.id.clone(), focused_card_id: None, cards: vec![] }], ..Default::default() };
    s.session().save(&snap).unwrap();
    assert!(s.session().load().unwrap().unwrap().spaces.is_empty());
}

#[test]
fn open_sweeps_leftover_private_profiles() {
    let dir = temp_dir("sweep");
    let path = dir.join("starlight.db");
    let private_id = {
        let s = Store::open(&path).unwrap();
        let p = s.profiles().create("Incognito", true).unwrap();
        let sp = space_in(&s, &p.id, "Secret");
        s.cards().insert(&sp.id, &Card::web("https://secret")).unwrap();
        s.profiles().create("Keep", false).unwrap();
        p.id
    }; // "crash": the private profile is still on disk
    let s = Store::open(&path).unwrap();
    assert!(s.profiles().get(&private_id).unwrap().is_none());
    assert_eq!(s.profiles().list().unwrap().len(), 2, "default + Keep");
    assert!(s.spaces().list(&private_id).unwrap().is_empty());
    drop(s);
    let _ = std::fs::remove_dir_all(dir);
}

// ------------------------------------------------------------------ S8

#[test]
fn default_profile_cannot_be_deleted() {
    let s = mem();
    assert!(matches!(s.profiles().delete(DEFAULT_PROFILE_ID), Err(Error::InvalidInput(_))));
    assert!(s.profiles().get(DEFAULT_PROFILE_ID).unwrap().is_some());
    assert!(s.profiles().create("  ", false).is_err());
    assert!(s.profiles().rename(DEFAULT_PROFILE_ID, "").is_err());
}

// ------------------------------------------------------------------ C2: hostile bundles

fn good_bundle() -> ExportBundle {
    let s = mem();
    let sp = space_in(&s, DEFAULT_PROFILE_ID, "Dash");
    let web = Card::web("https://mail.example");
    let widget = Card::widget("builtin.notes", json!({}));
    s.cards().insert(&sp.id, &web).unwrap();
    s.cards().insert(&sp.id, &widget).unwrap();
    s.layouts().save(&sp.id, Breakpoint::Xl, &[item(web.id(), 0, 0, 6, 4), item(widget.id(), 6, 0, 2, 2)]).unwrap();
    s.widget_state().set(widget.id(), "text", &json!("hola")).unwrap();
    s.transfer().export(DEFAULT_PROFILE_ID, None).unwrap()
}

fn rejects(b: &ExportBundle, what: &str) {
    let dst = mem();
    let r = dst.transfer().import(DEFAULT_PROFILE_ID, b, &ImportOptions { apply_settings: true });
    assert!(matches!(r, Err(Error::InvalidImport(_))), "{what}: {r:?}");
    assert!(dst.spaces().list(DEFAULT_PROFILE_ID).unwrap().is_empty(), "{what}: nothing written");
}

fn set_web_url(b: &mut ExportBundle, new: &str) {
    for c in &mut b.cards {
        if let Card::Web { url, .. } = &mut c.card {
            *url = new.into();
        }
    }
}

#[test]
fn import_rejects_hostile_bundles() {
    let good = good_bundle();
    for url in ["javascript:alert(1)", "file:///C:/Windows/System32", "data:text/html,<script>", "edge://settings", "about:blank"] {
        let mut b = good.clone();
        set_web_url(&mut b, url);
        rejects(&b, url);
    }
    type Mutator = Box<dyn Fn(&mut Settings)>;
    let settings_cases: Vec<(&str, Mutator)> = vec![
        ("js search", Box::new(|s| s.search_engine = "javascript:alert('{searchTerms}')".into())),
        ("file search", Box::new(|s| s.search_engine = "file:///C:/{searchTerms}".into())),
        ("http search", Box::new(|s| s.search_engine = "http://evil.example/?q={searchTerms}".into())),
        ("host search", Box::new(|s| s.search_engine = "https://{searchTerms}.evil.example/".into())),
        ("userinfo search", Box::new(|s| s.search_engine = "https://good.com@evil.com/?q={searchTerms}".into())),
        ("no terms", Box::new(|s| s.search_engine = "https://example.com/".into())),
        ("tiles huge", Box::new(|s| s.max_live_tiles = u32::MAX)),
        ("tiles 65", Box::new(|s| s.max_live_tiles = 65)),
        ("tiles 0", Box::new(|s| s.max_live_tiles = 0)),
        ("accent css", Box::new(|s| s.accent = "red;}body{display:none".into())),
        ("shadow nan", Box::new(|s| s.shadow = f64::NAN)),
        ("huge css", Box::new(|s| s.user_css = "a".repeat(MAX_USER_CSS_BYTES + 1))),
    ];
    for (what, f) in settings_cases {
        let mut b = good.clone();
        f(b.settings.as_mut().unwrap());
        rejects(&b, what);
    }

    let mut b = good.clone();
    b.spaces[0].accent = "url(https://evil)".into();
    rejects(&b, "space accent");

    let mut b = good.clone();
    b.spaces[0].name = "   ".into();
    rejects(&b, "blank space name");

    let mut b = good.clone();
    for c in &mut b.cards {
        if let Card::Widget { widget_id, .. } = &mut c.card {
            *widget_id = "../../evil".into();
        }
    }
    rejects(&b, "widget id traversal");

    let mut b = good.clone();
    b.layouts[0].items[0].x = 10; // 10 + 6 > 12
    rejects(&b, "x + w > cols");

    let mut b = good.clone();
    let tmpl = b.cards[0].clone();
    for i in 0..=MAX_IMPORT_CARDS {
        let mut c = tmpl.clone();
        if let Card::Web { id, .. } = &mut c.card {
            *id = format!("bulk-{i}");
        }
        b.cards.push(c);
    }
    rejects(&b, "too many cards");

    let mut b = good.clone();
    let k = b.widget_settings.keys().next().unwrap().clone();
    b.widget_settings.get_mut(&k).unwrap().insert("big".into(), json!("x".repeat(300 * 1024)));
    rejects(&b, "oversized widget state");

    // Oversized raw JSON is refused before parsing.
    let dst = mem();
    let huge = " ".repeat(MAX_IMPORT_BYTES + 1);
    assert!(matches!(dst.transfer().import_json(DEFAULT_PROFILE_ID, &huge, &ImportOptions::default()), Err(Error::InvalidImport(_))));
}

#[test]
fn import_rejects_group_cycles_and_cross_space_children() {
    let mut b = good_bundle();
    let sid = b.spaces[0].id.clone();
    let group = |id: &str, child: &str| ExportCard {
        space_id: sid.clone(),
        card: Card::Group { id: id.into(), title: id.into(), child_layout: vec![item(child, 0, 0, 1, 1)] },
    };
    let mut cyc = b.clone();
    cyc.cards.push(group("ga", "gb"));
    cyc.cards.push(group("gb", "ga"));
    rejects(&cyc, "A → B → A");

    let mut cyc3 = b.clone();
    cyc3.cards.push(group("g1", "g2"));
    cyc3.cards.push(group("g2", "g3"));
    cyc3.cards.push(group("g3", "g1"));
    rejects(&cyc3, "3-cycle");

    // Child in another space of the same bundle.
    let web_id = b.cards.iter().find(|c| matches!(c.card, Card::Web { .. })).unwrap().card.id().to_owned();
    b.spaces.push(ExportSpace { id: "other".into(), name: "Other".into(), accent: "#fff".into(), wallpaper: None, order: 1 });
    b.cards.push(ExportCard { space_id: "other".into(), card: Card::Group { id: "gx".into(), title: "X".into(), child_layout: vec![item(&web_id, 0, 0, 1, 1)] } });
    rejects(&b, "cross-space child");
}

#[test]
fn import_never_imports_user_css() {
    let mut b = good_bundle();
    b.settings.as_mut().unwrap().user_css = "* { display: none }".into();
    b.settings.as_mut().unwrap().theme = Theme::Dark;
    let dst = mem();
    dst.settings().set_json("userCss", &json!("/* mine */")).unwrap();
    let r = dst.transfer().import(DEFAULT_PROFILE_ID, &b, &ImportOptions { apply_settings: true }).unwrap();
    assert!(r.settings_applied);
    let s = dst.settings().get().unwrap();
    assert_eq!((s.theme, s.user_css.as_str()), (Theme::Dark, "/* mine */"));
    // Defaults: options object without fields means apply_settings = false.
    let o: ImportOptions = serde_json::from_value(json!({})).unwrap();
    assert!(!o.apply_settings);
    assert!(!ImportOptions::default().apply_settings);
}

#[test]
fn settings_validation_table() {
    let st = mem();
    let st = st.settings();
    for ok in ["https://www.google.com/search?q={searchTerms}", "https://duckduckgo.com/?q={searchTerms}&ia=web", "https://x.org/s/{searchTerms}"] {
        assert!(st.set_json("searchEngine", &json!(ok)).is_ok(), "{ok}");
    }
    for bad in ["javascript:{searchTerms}", "file:///{searchTerms}", "http://x/?q={searchTerms}", "https://{searchTerms}/", "https:///?q={searchTerms}", "google"] {
        assert!(st.set_json("searchEngine", &json!(bad)).is_err(), "{bad}");
    }
    assert!(st.set_json("maxLiveTiles", &json!(64)).is_ok());
    assert!(st.set_json("maxLiveTiles", &json!(65)).is_err());
    assert!(st.set_json("accent", &json!("#abc")).is_ok());
    assert!(st.set_json("accent", &json!("blue")).is_err());
}

// ------------------------------------------------------------------ S7: paths and manifests

fn manifest(id: &str) -> serde_json::Value {
    json!({"id": id, "name": "W", "version": "1.0.0", "apiVersion": 1, "entry": "dist/index.js", "permissions": ["storage", "network:api.example.com"]})
}

#[test]
fn widget_install_validates_ids_paths_and_manifest() {
    let s = mem();
    let w = s.widget_packages();
    for bad_id in ["../evil", "a/b", "a\\b", "..", ".", ""] {
        assert!(w.install(&manifest(bad_id), "C:/widgets/x").is_err(), "{bad_id:?}");
    }
    if cfg!(windows) {
        for bad_path in [r"\\attacker\share\w", "relative", r"C:\widgets\..\Windows", "C:\\w\0x", r"C:\w\x:ads"] {
            assert!(w.install(&manifest("ok.id"), bad_path).is_err(), "{bad_path:?}");
        }
    }
    let mut m = manifest("ok.id");
    m["entry"] = json!("../../outside.js");
    assert!(w.install(&m, "C:/widgets/x").is_err());
    let mut m = manifest("ok.id");
    m["permissions"] = json!(["network:*"]);
    assert!(w.install(&m, "C:/widgets/x").is_err());
    assert!(w.list().unwrap().is_empty());

    // install_in: canonicalized under the host root.
    let root = temp_dir("widgets");
    let pkg_dir = root.join("ok.id");
    std::fs::create_dir_all(&pkg_dir).unwrap();
    let outside = temp_dir("outside");
    let pkg = w.install_in(&manifest("ok.id"), pkg_dir.to_str().unwrap(), &root).unwrap();
    assert!(PathBuf::from(&pkg.installed_path).ends_with("ok.id"));
    assert!(w.install_in(&manifest("ok.id"), outside.to_str().unwrap(), &root).is_err());
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(outside);
}

#[test]
fn extension_add_validates_ids_and_paths() {
    let s = mem();
    let e = s.extensions();
    let p = DEFAULT_PROFILE_ID;
    assert!(e.add(p, "../x", "X", "C:/ext/x").is_err());
    assert!(e.add(p, "abc", "", "C:/ext/x").is_err());
    if cfg!(windows) {
        assert!(e.add(p, "abc", "X", r"\\smb.attacker\share\ext").is_err());
        assert!(e.add(p, "abc", "X", r"C:\ext\..\..\Users").is_err());
    }
    let root = temp_dir("ext");
    let dir = root.join("abc");
    std::fs::create_dir_all(&dir).unwrap();
    e.add_in(p, "abc", "X", dir.to_str().unwrap(), &root).unwrap();
    assert!(e.add_in(p, "abc", "X", root.to_str().unwrap(), &root).is_err(), "root itself");
    assert_eq!(e.list(p).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(root);
}

// ------------------------------------------------------------------ S11 / L2: cards and groups

#[test]
fn cards_reject_group_cycles_and_cross_space_children() {
    let s = mem();
    let a = space_in(&s, DEFAULT_PROFILE_ID, "A");
    let b = space_in(&s, DEFAULT_PROFILE_ID, "B");
    let w = Card::web("https://w");
    s.cards().insert(&a.id, &w).unwrap();
    let other = Card::web("https://o");
    s.cards().insert(&b.id, &other).unwrap();

    let ga = Card::Group { id: "ga".into(), title: "A".into(), child_layout: vec![item(w.id(), 0, 0, 1, 1)] };
    s.cards().insert(&a.id, &ga).unwrap();
    let gb = Card::Group { id: "gb".into(), title: "B".into(), child_layout: vec![item("ga", 0, 0, 1, 1)] };
    s.cards().insert(&a.id, &gb).unwrap();
    // ga → gb closes a cycle.
    let cyc = Card::Group { id: "ga".into(), title: "A".into(), child_layout: vec![item("gb", 0, 0, 1, 1)] };
    assert!(matches!(s.cards().update(&cyc), Err(Error::InvalidInput(_))));
    let selfish = Card::Group { id: "ga".into(), title: "A".into(), child_layout: vec![item("ga", 0, 0, 1, 1)] };
    assert!(s.cards().update(&selfish).is_err());
    // Child from another space / unknown child.
    let cross = Card::Group { id: "gc".into(), title: "C".into(), child_layout: vec![item(other.id(), 0, 0, 1, 1)] };
    assert!(s.cards().insert(&a.id, &cross).is_err());
    let ghost = Card::Group { id: "gd".into(), title: "D".into(), child_layout: vec![item("ghost", 0, 0, 1, 1)] };
    assert!(s.cards().insert(&a.id, &ghost).is_err());
    // Bad widget id.
    assert!(s.cards().insert(&a.id, &Card::widget("../../x", json!(null))).is_err());
}

#[test]
fn deleting_cards_cleans_groups_and_orphans() {
    let s = mem();
    let a = space_in(&s, DEFAULT_PROFILE_ID, "A");
    let shared = Card::web("https://shared");
    let only_child = Card::widget("builtin.notes", json!(null));
    let loose = Card::web("https://loose");
    for c in [&shared, &only_child, &loose] {
        s.cards().insert(&a.id, c).unwrap();
    }
    s.widget_state().set(only_child.id(), "k", &json!(1)).unwrap();
    let g = Card::Group {
        id: "g".into(),
        title: "G".into(),
        child_layout: vec![item(shared.id(), 0, 0, 1, 1), item(only_child.id(), 1, 0, 1, 1), item(loose.id(), 2, 0, 1, 1)],
    };
    s.cards().insert(&a.id, &g).unwrap();
    s.layouts().save(&a.id, Breakpoint::Xl, &[item("g", 0, 0, 4, 4), item(shared.id(), 4, 0, 4, 4)]).unwrap();

    // Deleting a child removes it from the group's childLayout (export → import stays valid).
    s.cards().delete(loose.id()).unwrap();
    match s.cards().require("g").unwrap() {
        Card::Group { child_layout, .. } => assert_eq!(child_layout.len(), 2),
        _ => unreachable!(),
    }
    let bundle = s.transfer().export(DEFAULT_PROFILE_ID, None).unwrap();
    mem().transfer().import(DEFAULT_PROFILE_ID, &bundle, &ImportOptions::default()).unwrap();

    // Deleting the group drops the child referenced only by it, keeps the shared one.
    s.cards().delete("g").unwrap();
    assert!(s.cards().get(only_child.id()).unwrap().is_none(), "orphan deleted");
    assert!(s.widget_state().all(only_child.id()).unwrap().is_empty());
    assert!(s.cards().get(shared.id()).unwrap().is_some(), "still in a layout");
}

#[test]
fn move_to_space_checks_profile_and_moves_descendants() {
    let s = mem();
    let a = space_in(&s, DEFAULT_PROFILE_ID, "A");
    let b = space_in(&s, DEFAULT_PROFILE_ID, "B");
    let p2 = s.profiles().create("Other", false).unwrap();
    let foreign = space_in(&s, &p2.id, "F");
    let child = Card::web("https://c");
    s.cards().insert(&a.id, &child).unwrap();
    let g = Card::Group { id: "g".into(), title: "G".into(), child_layout: vec![item(child.id(), 0, 0, 1, 1)] };
    s.cards().insert(&a.id, &g).unwrap();

    assert!(matches!(s.cards().move_to_space("g", &foreign.id), Err(Error::InvalidInput(_))));
    assert!(matches!(s.cards().move_to_space("g", "nope"), Err(Error::NotFound { .. })));
    s.cards().move_to_space("g", &b.id).unwrap();
    assert_eq!(s.cards().space_of(child.id()).unwrap(), b.id, "descendant follows its group");

    // Moving a child out of its group detaches it.
    s.cards().move_to_space(child.id(), &a.id).unwrap();
    match s.cards().require("g").unwrap() {
        Card::Group { child_layout, .. } => assert!(child_layout.is_empty()),
        _ => unreachable!(),
    }
}

#[test]
fn layouts_require_membership_and_fit_columns() {
    let s = mem();
    let a = space_in(&s, DEFAULT_PROFILE_ID, "A");
    let b = space_in(&s, DEFAULT_PROFILE_ID, "B");
    let c = Card::web("https://c");
    s.cards().insert(&a.id, &c).unwrap();
    assert!(s.layouts().save(&a.id, Breakpoint::Xl, &[item(c.id(), 6, 0, 6, 4)]).is_ok());
    assert!(s.layouts().save(&a.id, Breakpoint::Xl, &[item(c.id(), 7, 0, 6, 4)]).is_err(), "x+w > 12");
    assert!(s.layouts().save(&a.id, Breakpoint::Sm, &[item(c.id(), 0, 0, 5, 1)]).is_err(), "w > 4");
    assert!(s.layouts().save(&a.id, Breakpoint::Xl, &[item(c.id(), u32::MAX, 0, 2, 1)]).is_err(), "overflow");
    assert!(s.layouts().save(&b.id, Breakpoint::Xl, &[item(c.id(), 0, 0, 1, 1)]).is_err(), "card of another space");
    assert!(s.layouts().save(&a.id, Breakpoint::Xl, &[item("ghost", 0, 0, 1, 1)]).is_err());
}

// ------------------------------------------------------------------ spaces (L3, order, names)

#[test]
fn space_order_has_no_gaps_and_names_accents_are_validated() {
    let s = mem();
    let a = space_in(&s, DEFAULT_PROFILE_ID, "A");
    let b = space_in(&s, DEFAULT_PROFILE_ID, "B");
    let c = space_in(&s, DEFAULT_PROFILE_ID, "C");
    s.spaces().delete(&b.id).unwrap();
    let orders: Vec<i64> = s.spaces().list(DEFAULT_PROFILE_ID).unwrap().iter().map(|s| s.order).collect();
    assert_eq!(orders, [0, 1]);
    assert_eq!(s.spaces().require(&c.id).unwrap().order, 1);

    assert!(s.spaces().update(&a.id, SpaceUpdate { name: Some("  ".into()), ..Default::default() }).is_err());
    assert!(s.spaces().update(&a.id, SpaceUpdate { accent: Some("red;}".into()), ..Default::default() }).is_err());
    assert!(s.spaces().create(DEFAULT_PROFILE_ID, NewSpace { name: "x".into(), accent: Some("nope".into()), wallpaper: None }).is_err());
    assert!(s.spaces().create(DEFAULT_PROFILE_ID, NewSpace::named("x".repeat(200))).is_err());
}

#[test]
fn space_update_roundtrip_keeps_wallpaper() {
    let s = mem();
    let sp = s.spaces().create(DEFAULT_PROFILE_ID, NewSpace { name: "A".into(), accent: None, wallpaper: Some(json!({"kind":"mica"})) }).unwrap();
    let upd = SpaceUpdate { name: Some("B".into()), ..Default::default() };
    let wire = serde_json::to_value(&upd).unwrap();
    assert!(wire.get("wallpaper").is_none(), "None is not serialized as null");
    let back: SpaceUpdate = serde_json::from_value(wire).unwrap();
    assert_eq!(back.wallpaper, None);
    let after = s.spaces().update(&sp.id, back).unwrap();
    assert_eq!(after.wallpaper, Some(json!({"kind":"mica"})));
}

// ------------------------------------------------------------------ permissions

#[test]
fn permission_origins_are_normalized_and_kinds_validated() {
    let s = mem();
    let pm = s.permissions();
    let p = DEFAULT_PROFILE_ID;
    let stored = pm.set(p, "HTTPS://User:pw@Meet.Example.com:443/room?x#y", "camera", PermissionDecision::Deny, true).unwrap();
    assert_eq!(stored.origin, "https://meet.example.com");
    for alias in ["https://meet.example.com", "https://MEET.example.com/", "https://meet.example.com:443/other"] {
        assert_eq!(pm.decision(p, alias, "camera").unwrap(), PermissionDecision::Deny, "{alias}");
    }
    assert_eq!(pm.decision(p, "https://accounts.google.com@meet.example.com", "camera").unwrap(), PermissionDecision::Deny);
    assert_eq!(pm.decision(p, "http://meet.example.com", "camera").unwrap(), PermissionDecision::Ask, "scheme matters");
    for bad in ["javascript:alert(1)", "file:///C:/", "not an origin", "data:text/html,x"] {
        assert!(pm.set(p, bad, "camera", PermissionDecision::Allow, true).is_err(), "{bad}");
    }
    for bad in ["Camera", "x'; DROP", "a b", ""] {
        assert!(pm.set(p, "https://x.org", bad, PermissionDecision::Allow, true).is_err(), "{bad}");
    }
    assert_eq!(pm.clear_origin(p, "HTTPS://meet.example.com:443").unwrap(), 1);
}

// ------------------------------------------------------------------ history / bookmarks / misc

#[test]
fn heatmap_rejects_bad_offsets_and_limits_are_clamped() {
    let s = mem();
    let h = s.history();
    for bad in [-841, 841, i32::MIN, i32::MAX] {
        let q = HeatmapQuery { tz_offset_minutes: bad, ..Default::default() };
        assert!(matches!(h.heatmap(DEFAULT_PROFILE_ID, &q), Err(Error::InvalidInput(_))), "{bad}");
    }
    h.add(DEFAULT_PROFILE_ID, &NewVisit { url: "https://x".into(), title: None, visit_time: i64::MAX, transition: Transition::Link }).unwrap();
    let q = HeatmapQuery { tz_offset_minutes: 840, ..Default::default() };
    assert_eq!(h.heatmap(DEFAULT_PROFILE_ID, &q).unwrap().total, 1, "no overflow at i64::MAX");

    for i in 0..(MAX_QUERY_LIMIT + 5) {
        h.add(DEFAULT_PROFILE_ID, &NewVisit { url: format!("https://x/{i}"), title: None, visit_time: i64::from(i), transition: Transition::Link }).unwrap();
    }
    let all = h.query(DEFAULT_PROFILE_ID, &HistoryQuery { limit: Some(u32::MAX), ..Default::default() }).unwrap();
    assert_eq!(all.len(), MAX_QUERY_LIMIT as usize);
    assert_eq!(h.site_activity(DEFAULT_PROFILE_ID, None, None, u32::MAX).unwrap().len(), 1);
}

fn nested(depth: usize) -> Vec<BookmarkImport> {
    let mut node = BookmarkImport::Bookmark { title: "leaf".into(), url: "https://leaf".into(), added_at: None };
    for i in 0..depth {
        node = BookmarkImport::Folder { title: format!("f{i}"), children: vec![node] };
    }
    vec![node]
}

#[test]
fn bookmark_import_and_tree_are_depth_limited_and_iterative() {
    let s = mem();
    let b = s.bookmarks();
    // 63 folders + the bookmark = depth 64: accepted.
    assert_eq!(b.import(DEFAULT_PROFILE_ID, None, &nested(MAX_BOOKMARK_DEPTH - 1)).unwrap(), MAX_BOOKMARK_DEPTH);
    let tree = b.tree(DEFAULT_PROFILE_ID).unwrap();
    let mut depth = 0;
    let mut level = &tree;
    while let Some(n) = level.first() {
        depth += 1;
        level = &n.children;
    }
    assert_eq!(depth, MAX_BOOKMARK_DEPTH);
    // One more level is rejected atomically.
    let before = b.tree(DEFAULT_PROFILE_ID).unwrap();
    assert!(matches!(b.import(DEFAULT_PROFILE_ID, None, &nested(MAX_BOOKMARK_DEPTH)), Err(Error::InvalidInput(_))));
    assert_eq!(b.tree(DEFAULT_PROFILE_ID).unwrap(), before);
    assert!(b.search(DEFAULT_PROFILE_ID, "leaf", u32::MAX).unwrap().len() == 1);
}

#[test]
fn downloads_and_widget_state_reject_bad_sizes() {
    let s = mem();
    let d = s.downloads();
    let input = |total| NewDownload { id: None, url: "https://x/f".into(), file: "C:\\f".into(), mime: None, total };
    assert!(d.start(DEFAULT_PROFILE_ID, input(Some(-1))).is_err());
    let dl = d.start(DEFAULT_PROFILE_ID, input(Some(10))).unwrap();
    assert!(d.progress(&dl.id, -5, None).is_err());
    assert!(d.progress(&dl.id, 5, Some(-1)).is_err());
    assert_eq!(d.progress(&dl.id, 5, None).unwrap().received, 5);
    assert!(d.start(DEFAULT_PROFILE_ID, NewDownload { file: "C:\\a\0b".into(), ..input(None) }).is_err());

    let st = s.widget_state();
    assert!(st.set("inst", "k", &json!("x".repeat(300 * 1024))).is_err());
    assert!(st.set("inst", "", &json!(1)).is_err());
}

#[test]
fn widget_state_dies_with_its_space() {
    let s = mem();
    let sp = space_in(&s, DEFAULT_PROFILE_ID, "A");
    let w = Card::widget("builtin.notes", json!(null));
    s.cards().insert(&sp.id, &w).unwrap();
    s.widget_state().set(w.id(), "k", &json!(1)).unwrap();
    s.spaces().delete(&sp.id).unwrap();
    assert!(s.widget_state().all(w.id()).unwrap().is_empty());
}

#[test]
fn widget_state_refuses_private_cards_and_caps_key_count() {
    let s = mem();
    let priv_prof = s.profiles().create("Incognito", true).unwrap();
    let priv_sp = space_in(&s, &priv_prof.id, "Secret");
    let priv_widget = Card::widget("builtin.notes", json!(null));
    s.cards().insert(&priv_sp.id, &priv_widget).unwrap();
    assert!(matches!(
        s.widget_state().set(priv_widget.id(), "k", &json!(1)),
        Err(Error::InvalidInput(_))
    ));
    assert!(s.widget_state().all(priv_widget.id()).unwrap().is_empty());

    let pub_sp = space_in(&s, DEFAULT_PROFILE_ID, "Work");
    let pub_widget = Card::widget("builtin.notes", json!(null));
    s.cards().insert(&pub_sp.id, &pub_widget).unwrap();
    for i in 0..MAX_WIDGET_STATE_KEYS {
        s.widget_state().set(pub_widget.id(), &format!("k{i}"), &json!(i)).unwrap();
    }
    // Updating an existing key at the limit succeeds, adding a new one fails.
    s.widget_state().set(pub_widget.id(), "k0", &json!("updated")).unwrap();
    assert!(matches!(
        s.widget_state().set(pub_widget.id(), "overflow", &json!(1)),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn session_save_drops_unknown_spaces() {
    let s = mem();
    let temp_sp = space_in(&s, DEFAULT_PROFILE_ID, "DeletedBeforeSave");
    let snap = SessionSnapshot {
        profile_id: Some(DEFAULT_PROFILE_ID.into()),
        active_space_id: Some(temp_sp.id.clone()),
        spaces: vec![SessionSpace {
            space_id: temp_sp.id.clone(),
            focused_card_id: None,
            cards: vec![SessionCard {
                card_id: "c1".into(),
                url: Some("https://secret.example/".into()),
                title: None,
                live: true,
                extra: json!(null),
            }],
        }],
        ..Default::default()
    };
    s.spaces().delete(&temp_sp.id).unwrap();
    s.session().save(&snap).unwrap();
    let loaded = s.session().load().unwrap().unwrap();
    assert!(loaded.spaces.is_empty());
    assert_eq!(loaded.active_space_id, None);
}

#[test]
fn bookmarks_reject_private_profiles_bad_urls_and_excess_depth() {
    let s = mem();
    let b = s.bookmarks();
    let priv_prof = s.profiles().create("Incognito", true).unwrap();
    assert!(matches!(b.create_folder(&priv_prof.id, None, "F", None), Err(Error::InvalidInput(_))));
    assert!(matches!(b.create_bookmark(&priv_prof.id, None, "B", "https://a.b", None), Err(Error::InvalidInput(_))));
    assert!(matches!(b.import(&priv_prof.id, None, &nested(1)), Err(Error::InvalidInput(_))));

    let bm = b.create_bookmark(DEFAULT_PROFILE_ID, None, "Ok", "https://a.b", None).unwrap();
    for bad_url in ["", "javascript:alert(1)", "file:///C:/x", "https://a.b\n", " https://a.b"] {
        assert!(matches!(b.create_bookmark(DEFAULT_PROFILE_ID, None, "Bad", bad_url, None), Err(Error::InvalidInput(_))), "{bad_url:?}");
        assert!(matches!(b.update(&bm.id, "Bad", Some(bad_url)), Err(Error::InvalidInput(_))), "{bad_url:?}");
    }
    assert!(matches!(b.update(&bm.id, &"x".repeat(1025), None), Err(Error::InvalidInput(_))));

    // Depth enforcement across create_folder, import, and move_to.
    let mut parent: Option<String> = None;
    for i in 0..MAX_BOOKMARK_DEPTH {
        let f = b.create_folder(DEFAULT_PROFILE_ID, parent.as_deref(), &format!("d{i}"), None).unwrap();
        parent = Some(f.id);
    }
    let deepest = parent.as_deref().unwrap();
    assert!(matches!(b.create_folder(DEFAULT_PROFILE_ID, Some(deepest), "too-deep", None), Err(Error::InvalidInput(_))));
    assert!(matches!(b.import(DEFAULT_PROFILE_ID, Some(deepest), &nested(0)), Err(Error::InvalidInput(_))));
    let top_folder = b.create_folder(DEFAULT_PROFILE_ID, None, "Top", None).unwrap();
    b.create_bookmark(DEFAULT_PROFILE_ID, Some(&top_folder.id), "Child", "https://c.b", None).unwrap();
    assert!(matches!(b.move_to(&top_folder.id, Some(deepest), None), Err(Error::InvalidInput(_))));
}

#[test]
fn history_batch_validation_and_duration_saturation() {
    let s = mem();
    let h = s.history();
    let priv_prof = s.profiles().create("Incognito", true).unwrap();
    let visits = vec![
        NewVisit { url: "https://a.example/1".into(), title: Some("A1".into()), visit_time: 10, transition: Transition::Link },
        NewVisit { url: "https://a.example/2".into(), title: Some("A2".into()), visit_time: 20, transition: Transition::Typed },
    ];
    assert_eq!(h.add_batch(&priv_prof.id, &visits).unwrap(), 0);
    assert_eq!(h.add_batch(DEFAULT_PROFILE_ID, &visits).unwrap(), 2);

    // Invalid batch is atomic.
    let bad_batch = vec![
        NewVisit { url: "https://b.example/1".into(), title: None, visit_time: 30, transition: Transition::Link },
        NewVisit { url: "https://b.example/\0bad".into(), title: None, visit_time: 40, transition: Transition::Link },
    ];
    assert!(matches!(h.add_batch(DEFAULT_PROFILE_ID, &bad_batch), Err(Error::InvalidInput(_))));
    assert_eq!(h.query(DEFAULT_PROFILE_ID, &HistoryQuery::default()).unwrap().len(), 2);

    // Title length and control-char URL checks.
    assert!(matches!(h.add(DEFAULT_PROFILE_ID, &NewVisit { url: "https://c.example/\n".into(), title: None, visit_time: 50, transition: Transition::Link }), Err(Error::InvalidInput(_))));
    assert!(matches!(h.add(DEFAULT_PROFILE_ID, &NewVisit { url: "https://c.example/".into(), title: Some("t".repeat(1025)), visit_time: 50, transition: Transition::Link }), Err(Error::InvalidInput(_))));
    let id1 = h.query(DEFAULT_PROFILE_ID, &HistoryQuery::default()).unwrap()[0].id;
    assert!(matches!(h.set_title(id1, &"t".repeat(1025)), Err(Error::InvalidInput(_))));

    // Duration saturation keeps INTEGER type and site_activity decodes cleanly.
    let id2 = h.query(DEFAULT_PROFILE_ID, &HistoryQuery::default()).unwrap()[1].id;
    h.add_duration(id1, i64::MAX).unwrap();
    h.add_duration(id1, 1000).unwrap();
    h.add_duration(id2, i64::MAX).unwrap();
    assert!(h.get(id1).unwrap().is_some());
    assert!(!h.site_activity(DEFAULT_PROFILE_ID, None, None, 10).unwrap().is_empty());
}

#[test]
fn downloads_interrupt_stale_includes_paused() {
    let s = mem();
    let d = s.downloads();
    let dl = d
        .start(DEFAULT_PROFILE_ID, NewDownload { id: Some("paused-1".into()), url: "https://x/f.zip".into(), file: "C:\\f.zip".into(), ..Default::default() })
        .unwrap();
    d.transition(&dl.id, DownloadState::Paused, None).unwrap();
    assert_eq!(d.interrupt_stale().unwrap(), 1);
    assert_eq!(d.require(&dl.id).unwrap().state, DownloadState::Interrupted);
}
