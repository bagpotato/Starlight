use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use sl_core::{Card, NewSpace, Store, DEFAULT_PROFILE_ID};

use super::*;

fn core() -> StoreCore {
    StoreCore::new(Arc::new(Mutex::new(Store::open_in_memory().unwrap())))
}

fn owner() -> TileOwner {
    TileOwner { profile_id: DEFAULT_PROFILE_ID.into(), private: false }
}

fn call(c: &mut StoreCore, name: &str, params: Value) -> Result<Value, RpcError> {
    let method = StoreMethod::parse(name, params).expect("parse");
    match c.handle(Job::Rpc { layer: UiLayer::Base, id: 1, method }) {
        Some(Done::Reply { result, .. }) => result,
        other => panic!("{other:?}"),
    }
}

fn visit(tile: &str, owner: TileOwner, url: &str, at: i64) -> Job {
    Job::Visit { tile: tile.into(), owner, url: url.into(), title: None, transition: Transition::Link, at }
}

#[test]
fn rpc_maps_values_and_error_codes() {
    let mut c = core();
    let space = call(&mut c, "store.spaces.create", json!({"space":{"name":"Trabajo"}})).unwrap();
    let sid = space["id"].as_str().unwrap().to_owned();
    assert_eq!(space["profileId"], DEFAULT_PROFILE_ID);

    let card = json!({"kind":"web","id":"c1","url":"https://example.com"});
    assert_eq!(call(&mut c, "store.cards.insert", json!({"spaceId":sid,"card":card})).unwrap(), Value::Null);
    assert_eq!(call(&mut c, "store.cards.list", json!({"spaceId":sid})).unwrap()[0]["url"], "https://example.com");

    // Optimistic layout saves.
    let items = json!([{"i":"c1","x":0,"y":0,"w":6,"h":4}]);
    let v1 = call(&mut c, "store.layouts.saveIfVersion", json!({"spaceId":sid,"breakpoint":"xl","items":items,"expectedVersion":0}))
        .unwrap();
    assert_eq!(v1, json!(1));
    let conflict =
        call(&mut c, "store.layouts.saveIfVersion", json!({"spaceId":sid,"breakpoint":"xl","items":items,"expectedVersion":0}))
            .unwrap();
    assert_eq!(conflict, Value::Null);
    assert_eq!(call(&mut c, "store.layouts.all", json!({"spaceId":sid})).unwrap()["xl"][0]["w"], 6);

    // sl_core::Error::code() becomes error.code.
    let e = call(&mut c, "store.spaces.update", json!({"id":"nope","update":{"name":"x"}})).unwrap_err();
    assert_eq!(e.code, "notFound");
    let e = call(&mut c, "store.history.delete", json!({"id":1})).map(|_| ());
    assert!(e.is_ok());
    let e = call(&mut c, "store.settings.update", json!({"patch":{"radius":999}})).unwrap_err();
    assert_eq!(e.code, "invalidInput");
    let e = call(&mut c, "store.transfer.import", json!({"bundle":{"version":99,"spaces":[],"cards":[],"layouts":[]}}))
        .unwrap_err();
    assert_eq!(e.code, "invalidImport");

    // Settings and the UI blob.
    assert_eq!(call(&mut c, "store.loadState", json!({})).unwrap(), Value::Null);
    call(&mut c, "store.saveState", json!({"state":{"a":1}})).unwrap();
    assert_eq!(call(&mut c, "store.loadState", json!({})).unwrap(), json!({"a":1}));
    assert!(call(&mut c, "store.settings.get", json!({})).unwrap()["radius"].is_number());

    // Bookmarks need a url.
    let e = call(&mut c, "store.bookmarks.createBookmark", json!({"title":"x"})).unwrap_err();
    assert_eq!(e.code, sl_ipc::codes::BAD_PARAMS);

    // Export / import round trip.
    let bundle = call(&mut c, "store.transfer.export", json!({})).unwrap();
    assert_eq!(bundle["spaces"][0]["name"], "Trabajo");
    let report = call(&mut c, "store.transfer.import", json!({"bundle":bundle})).unwrap();
    assert_eq!(report["spaceIds"].as_object().unwrap().len(), 1);
}

#[test]
fn history_is_written_from_navigation() {
    let mut c = core();
    assert!(c.handle(visit("t1", owner(), "https://example.com/a", 1_000)).is_none());
    c.handle(Job::Title { tile: "t1".into(), title: "Example".into() });
    // Next page of the same tile closes the first visit (duration 4 s).
    c.handle(visit("t1", owner(), "https://example.com/b", 5_000));
    // Not real pages: ignored.
    c.handle(visit("t1", owner(), "about:blank", 6_000));
    c.handle(Job::TileClosed { tile: "t1".into() });

    let hist = call(&mut c, "store.history.search", json!({})).unwrap();
    let entries = hist.as_array().unwrap();
    assert_eq!(entries.len(), 2, "{hist}");
    let a = entries.iter().find(|e| e["url"] == "https://example.com/a").unwrap();
    assert_eq!(a["title"], "Example");
    assert_eq!(a["durationMs"], 4_000);
    assert_eq!(a["host"], "example.com");
    let b = entries.iter().find(|e| e["url"] == "https://example.com/b").unwrap();
    assert_eq!(b["durationMs"], 1_000, "closed by the about:blank navigation");

    let sites = call(&mut c, "store.history.siteActivity", json!({})).unwrap();
    assert_eq!(sites[0]["host"], "example.com");
    assert_eq!(sites[0]["visits"], 2);
    let heat = call(&mut c, "store.getActivityHeatmap", json!({})).unwrap();
    assert_eq!(heat["total"], 2);
}

#[test]
fn private_tiles_and_profiles_write_no_history() {
    let mut c = core();
    // InPrivate tile on the default profile.
    let inprivate = TileOwner { profile_id: DEFAULT_PROFILE_ID.into(), private: true };
    c.handle(visit("p1", inprivate.clone(), "https://secret.example", 1));
    c.handle(Job::Title { tile: "p1".into(), title: "secreto".into() });
    // Private profile.
    let profile = call(&mut c, "store.profiles.create", json!({"name":"Privado","private":true})).unwrap();
    let private_profile = TileOwner { profile_id: profile["id"].as_str().unwrap().into(), private: false };
    c.handle(visit("p2", private_profile.clone(), "https://secret2.example", 2));
    assert_eq!(call(&mut c, "store.history.search", json!({})).unwrap(), json!([]));
    let pid = private_profile.profile_id.clone();
    assert_eq!(call(&mut c, "store.history.search", json!({"profileId":pid})).unwrap(), json!([]));

    // Nor downloads / remembered permissions.
    let progress = DownloadProgress {
        id: "dl-1-1".into(),
        url: "https://d/f".into(),
        file: "C:\\f".into(),
        received: 1,
        total: None,
        state: DownloadState::InProgress,
        tile_id: Some("p1".into()),
    };
    c.handle(Job::Download { owner: inprivate.clone(), progress });
    assert_eq!(call(&mut c, "store.downloads.list", json!({})).unwrap(), json!([]));
    c.handle(Job::PermissionRemember {
        owner: inprivate.clone(),
        origin: "https://a".into(),
        kind: "camera".into(),
        decision: CoreDecision::Allow,
    });
    assert_eq!(call(&mut c, "store.permissions.list", json!({})).unwrap(), json!([]));
}

#[test]
fn remembered_permissions_answer_future_requests() {
    let mut c = core();
    let lookup = |c: &mut StoreCore, owner: TileOwner, kind: &str| match c.handle(Job::PermissionLookup {
        request_id: 9,
        owner,
        origin: "https://meet.example".into(),
        kind: kind.into(),
    }) {
        Some(Done::Permission { request_id: 9, decision }) => decision,
        other => panic!("{other:?}"),
    };
    assert_eq!(lookup(&mut c, owner(), "camera"), None, "nothing stored: ask the UI");

    c.handle(Job::PermissionRemember {
        owner: owner(),
        origin: "https://meet.example".into(),
        kind: "camera".into(),
        decision: CoreDecision::Allow,
    });
    assert_eq!(lookup(&mut c, owner(), "camera"), Some(PermissionDecision::Allow));
    assert_eq!(lookup(&mut c, owner(), "microphone"), None);

    // Compat path: without a live request (only the bridge knows those) nothing is
    // written, and never into the default profile (C1).
    let e = call(
        &mut c,
        "store.respondPermission",
        json!({"requestId":"3","origin":"https://meet.example","kind":"microphone","allow":false,"remember":true}),
    )
    .unwrap_err();
    assert_eq!(e.code, "notFound");
    assert_eq!(lookup(&mut c, owner(), "microphone"), None);

    // Not remembered (session-only) decisions don't auto-answer.
    call(
        &mut c,
        "store.permissions.set",
        json!({"origin":"https://meet.example","kind":"geolocation","decision":"allow","remembered":false}),
    )
    .unwrap();
    assert_eq!(lookup(&mut c, owner(), "geolocation"), None);
    // Private tiles always ask.
    assert_eq!(lookup(&mut c, TileOwner { private: true, ..owner() }, "camera"), None);
}

#[test]
fn downloads_are_persisted_and_stale_ones_interrupted() {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let mut c = StoreCore::new(store.clone());
    let mut p = DownloadProgress {
        id: "dl-5-1".into(),
        url: "https://d/f.zip".into(),
        file: "C:\\f.zip".into(),
        received: 10,
        total: Some(100),
        state: DownloadState::InProgress,
        tile_id: Some("t".into()),
    };
    c.handle(Job::Download { owner: owner(), progress: p.clone() });
    p.received = 100;
    p.state = DownloadState::Completed;
    c.handle(Job::Download { owner: owner(), progress: p.clone() });
    c.handle(Job::Download { owner: owner(), progress: p.clone() }); // duplicate completed: no error
    let list = call(&mut c, "store.downloads.list", json!({})).unwrap();
    assert_eq!(list[0]["state"], "completed");
    assert_eq!(list[0]["received"], 100);

    // A second one left in progress when the app dies...
    let q = DownloadProgress { id: "dl-5-2".into(), state: DownloadState::InProgress, ..p };
    c.handle(Job::Download { owner: owner(), progress: q });
    drop(c);
    // ...is interrupted by the next start.
    let mut c2 = StoreCore::new(store);
    let list = call(&mut c2, "store.downloads.list", json!({})).unwrap();
    let second = list.as_array().unwrap().iter().find(|d| d["id"] == "dl-5-2").unwrap();
    assert_eq!(second["state"], "interrupted");
}

#[test]
fn session_is_saved_and_restored() {
    let mut c = core();
    let (s1, s2, private_space, c_priv);
    {
        let s = c.store().lock().unwrap();
        s1 = s.spaces().create(DEFAULT_PROFILE_ID, NewSpace::named("Uno")).unwrap().id;
        s2 = s.spaces().create(DEFAULT_PROFILE_ID, NewSpace::named("Dos")).unwrap().id;
        for (space, id) in [(&s1, "a"), (&s1, "b"), (&s2, "c")] {
            let Card::Web { url, .. } = Card::web("https://x") else { unreachable!() };
            let card = Card::Web { id: id.into(), url, title: None, pill: None, muted: None, zoom: None, suspended: None };
            s.cards().insert(space, &card).unwrap();
        }
        let p = s.profiles().create("Privado", true).unwrap();
        private_space = s.spaces().create(&p.id, NewSpace::named("P")).unwrap().id;
        let card = Card::web("https://secret");
        c_priv = card.id().to_owned();
        s.cards().insert(&private_space, &card).unwrap();
    }
    let tile = |id: &str, url: &str, live: bool| SessionTile {
        id: id.into(),
        owner: owner(),
        url: url.into(),
        title: Some(format!("T {id}")),
        live,
    };
    let tiles = vec![
        tile("a", "https://a.example/", true),
        tile("b", "https://b.example/", false), // suspended
        tile("c", "https://c.example/", true),
        tile("unknown", "https://nope/", true), // not a stored card
        SessionTile { id: c_priv.clone(), owner: TileOwner { profile_id: "x".into(), private: true }, ..tile("p", "https://secret", true) },
    ];
    assert!(c.handle(Job::SessionSave { tiles, focused: Some("c".into()) }).is_none());

    let snap = call(&mut c, "store.session.load", json!({})).unwrap();
    assert_eq!(snap["activeSpaceId"], json!(s2));
    assert_eq!(snap["spaces"].as_array().unwrap().len(), 2, "{snap}");

    let Some(Done::Restore(plan)) = c.handle(Job::SessionRestore) else { panic!() };
    assert_eq!(plan.active_space_id.as_deref(), Some(s2.as_str()));
    let ids: Vec<&str> = plan.tiles.iter().map(|(t, _)| t.id.as_str()).collect();
    assert_eq!(ids, ["a", "c"], "only live, stored, non-private cards");
    let (a, owner_a) = &plan.tiles[0];
    assert_eq!((a.url.as_str(), a.space_id.as_str(), a.title.as_deref()), ("https://a.example/", s1.as_str(), Some("T a")));
    assert_eq!(owner_a, &owner());
    let _ = private_space;
}

#[test]
fn service_runs_jobs_on_its_thread_and_wakes() {
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let mut svc = StoreService::start(
        Store::open_in_memory().unwrap(),
        Box::new(move || {
            let _ = tx.lock().unwrap().send(());
        }),
    );
    let method = StoreMethod::parse("store.profiles.list", Value::Null).unwrap();
    svc.send(Job::Rpc { layer: UiLayer::Overlay, id: 42, method });
    rx.recv_timeout(Duration::from_secs(5)).expect("wake");
    let done = svc.drain();
    match &done[..] {
        [Done::Reply { layer: UiLayer::Overlay, id: 42, result: Ok(v) }] => assert_eq!(v[0]["id"], DEFAULT_PROFILE_ID),
        other => panic!("{other:?}"),
    }
    svc.shutdown();
}

#[test]
fn private_profiles_are_never_written_even_if_the_owner_says_otherwise() {
    let mut c = core();
    let profile = call(&mut c, "store.profiles.create", json!({"name":"Privado","private":true})).unwrap();
    let pid = profile["id"].as_str().unwrap().to_owned();
    // The UI forgot `private: true` on the tile: the DB flag still wins.
    let sneaky = TileOwner { profile_id: pid.clone(), private: false };
    c.handle(Job::PermissionRemember {
        owner: sneaky.clone(),
        origin: "https://a.example".into(),
        kind: "camera".into(),
        decision: CoreDecision::Allow,
    });
    let progress = DownloadProgress {
        id: "dl-9-1".into(),
        url: "https://d/f".into(),
        file: r"C:".into(),
        received: 1,
        total: None,
        state: DownloadState::InProgress,
        tile_id: Some("p".into()),
    };
    c.handle(Job::Download { owner: sneaky.clone(), progress });
    for (method, params) in [
        ("store.permissions.list", json!({"profileId":pid})),
        ("store.downloads.list", json!({"profileId":pid})),
        ("store.permissions.list", json!({})),
        ("store.downloads.list", json!({})),
    ] {
        assert_eq!(call(&mut c, method, params).unwrap(), json!([]), "{method}");
    }
    // Lookups for it never auto-answer; unknown profiles fail closed too.
    let lookup = |c: &mut StoreCore, owner: TileOwner| match c.handle(Job::PermissionLookup {
        request_id: 1,
        owner,
        origin: "https://a.example".into(),
        kind: "camera".into(),
    }) {
        Some(Done::Permission { decision, .. }) => decision,
        other => panic!("{other:?}"),
    };
    assert_eq!(lookup(&mut c, sneaky), None);
    assert!(!persistable(&c.store().lock().unwrap(), &TileOwner { profile_id: "ghost".into(), private: false }));
    assert!(persistable(&c.store().lock().unwrap(), &owner()));
}

#[test]
fn interrupted_downloads_can_resume() {
    let mut c = core();
    let mut p = DownloadProgress {
        id: "dl-7-1".into(),
        url: "https://d/big.iso".into(),
        file: "C:/big.iso".into(),
        received: 10,
        total: Some(100),
        state: DownloadState::InProgress,
        tile_id: Some("t".into()),
    };
    c.handle(Job::Download { owner: owner(), progress: p.clone() });
    p.state = DownloadState::Interrupted;
    c.handle(Job::Download { owner: owner(), progress: p.clone() });
    p.state = DownloadState::InProgress;
    p.received = 50;
    c.handle(Job::Download { owner: owner(), progress: p.clone() });
    let list = call(&mut c, "store.downloads.list", json!({})).unwrap();
    assert_eq!(list[0]["state"], "inProgress", "{list}");
    assert_eq!(list[0]["received"], 50);
    p.state = DownloadState::Completed;
    p.received = 100;
    c.handle(Job::Download { owner: owner(), progress: p });
    let list = call(&mut c, "store.downloads.list", json!({})).unwrap();
    assert_eq!(list[0]["state"], "completed");
}

#[test]
fn widget_and_extension_installs_need_a_host_root() {
    let mut c = core();
    let e = call(
        &mut c,
        "store.extensions.add",
        json!({"id":"ext","name":"E","path":r"\\evil\share\ext"}),
    )
    .unwrap_err();
    assert_eq!(e.code, sl_ipc::codes::UNSUPPORTED, "no root configured: refused");
    let root = std::env::temp_dir().join(format!("sl-roots-{}", std::process::id()));
    let ext_dir = root.join("extensions");
    std::fs::create_dir_all(ext_dir.join("good")).unwrap();
    let store = c.store().clone();
    let mut c2 = StoreCore::with_roots(store, Roots { widgets: None, extensions: Some(ext_dir.clone()) });
    let outside = call(&mut c2, "store.extensions.add", json!({"id":"x","name":"X","path":root.to_string_lossy()}));
    assert!(outside.is_err(), "outside the root");
    let inside = ext_dir.join("good");
    call(&mut c2, "store.extensions.add", json!({"id":"good","name":"G","path":inside.to_string_lossy()})).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn deleting_a_profile_wipes_its_data_and_queues_the_webview2_folder() {
    let s = Store::open_in_memory().unwrap();
    let p = s.profiles().create("Trabajo", false).unwrap();
    let visit = sl_core::NewVisit { url: "https://w.example/".into(), title: None, visit_time: 5, transition: Transition::Link };
    s.history().add(&p.id, &visit).unwrap();
    s.permissions().set(&p.id, "https://w.example", "camera", sl_core::PermissionDecision::Allow, true).unwrap();
    let root = std::env::temp_dir().join(format!("sl-del-profile-{}", std::process::id()));
    std::fs::create_dir_all(root.join(&p.id).join("ext-1")).unwrap();
    std::fs::create_dir_all(root.join("default").join("ext-2")).unwrap();
    let roots = Roots { widgets: None, extensions: Some(root.clone()) };

    // `default` can never be deleted.
    assert_eq!(delete_profile_data(&s, &roots, DEFAULT_PROFILE_ID, None).unwrap_err().code, "invalidInput");

    delete_profile_data(&s, &roots, &p.id, Some(format!("p-{}", p.id))).unwrap();
    assert!(s.profiles().get(&p.id).unwrap().is_none());
    assert!(s.history().query(&p.id, &Default::default()).unwrap().is_empty(), "history cascaded");
    assert!(s.permissions().list(&p.id).unwrap().is_empty(), "permissions cascaded");
    assert!(!root.join(&p.id).exists(), "extension copies removed");
    assert!(root.join("default").join("ext-2").exists(), "other profiles untouched");
    let pending = s.settings().get_json(crate::extensions_host::PENDING_WIPE_KEY).unwrap().unwrap();
    assert_eq!(pending, json!([format!("p-{}", p.id)]));

    // The next start wipes the WebView2 folder and clears the queue.
    let udf = root.join("udf");
    let folder = crate::extensions_host::profile_data_dirs(&udf, &format!("p-{}", p.id)).remove(0);
    std::fs::create_dir_all(folder.join("Network")).unwrap();
    std::fs::write(folder.join("Network").join("Cookies"), b"secret").unwrap();
    sweep_profile_wipes(&s, &udf);
    assert!(!folder.exists(), "cookies and site data gone");
    assert!(s.settings().get_json(crate::extensions_host::PENDING_WIPE_KEY).unwrap().is_none());
    // Deleting a profile sl-core never knew (UI-only) still succeeds.
    delete_profile_data(&s, &roots, "ui-only", None).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn clear_browsing_data_respects_range_and_kinds() {
    let s = Store::open_in_memory().unwrap();
    for (url, at) in [("https://old.example/", 1_000), ("https://new.example/", 9_000)] {
        let v = sl_core::NewVisit { url: url.into(), title: None, visit_time: at, transition: Transition::Link };
        s.history().add(DEFAULT_PROFILE_ID, &v).unwrap();
    }
    s.permissions().set(DEFAULT_PROFILE_ID, "https://a.example", "camera", sl_core::PermissionDecision::Deny, true).unwrap();
    let mut p = sl_ipc::ClearBrowsingDataParams { from: Some(5_000), to: Some(10_000), history: true, ..Default::default() };
    clear_profile_data(&s, &p).unwrap();
    let left: Vec<String> = s.history().query(DEFAULT_PROFILE_ID, &Default::default()).unwrap().into_iter().map(|h| h.url).collect();
    assert_eq!(left, vec!["https://old.example/"], "only the range");
    assert_eq!(s.permissions().list(DEFAULT_PROFILE_ID).unwrap().len(), 1, "not asked");
    p.permissions = true;
    clear_profile_data(&s, &p).unwrap();
    assert!(s.permissions().list(DEFAULT_PROFILE_ID).unwrap().is_empty());
    // Bad ranges are refused; private spaces have nothing in sl-core.
    let bad = sl_ipc::ClearBrowsingDataParams { from: Some(10), to: Some(5), history: true, ..Default::default() };
    assert!(clear_profile_data(&s, &bad).is_err());
    let private = sl_ipc::ClearBrowsingDataParams { private: Some(true), history: true, ..Default::default() };
    clear_profile_data(&s, &private).unwrap();
    assert_eq!(s.history().query(DEFAULT_PROFILE_ID, &Default::default()).unwrap().len(), 1);
}

#[test]
fn settings_set_key_strips_private_from_ui_state() {
    let mut c = core();
    let blob = json!({
        "version": 1,
        "profiles": [{"id":"default","name":"Personal","private":false},{"id":"priv","name":"P","private":true}],
        "activeSpaceId": "sp",
        "spaces": [
            {"id":"s1","profileId":"default","name":"Normal","accent":"#3B82F6","order":0,"layouts":{}},
            {"id":"sp","profileId":"priv","name":"Secreto","accent":"#000000","order":1,"layouts":{"xl":[{"i":"c2","x":0,"y":0,"w":4,"h":3}]}}
        ],
        "cards": {"c2": {"kind":"web","id":"c2","url":"https://secret.example"}}
    });
    call(&mut c, "store.settings.setKey", json!({"key": UI_STATE_KEY, "value": blob})).unwrap();
    let saved = call(&mut c, "store.loadState", json!({})).unwrap();
    assert!(!saved.to_string().contains("secret.example"));
    assert_eq!(saved["activeSpaceId"], "s1");
}
