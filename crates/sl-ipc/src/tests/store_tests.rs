use serde_json::{Value, json};

use crate::store::*;
use crate::{Method, RpcError, codes};

fn parse(name: &str, params: Value) -> StoreMethod {
    let m = StoreMethod::parse(name, params).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(m.name(), name);
    // Wire round trip through the `{method, params}` envelope.
    let v = serde_json::to_value(&m).unwrap();
    assert_eq!(v["method"], name);
    let back: StoreMethod = serde_json::from_value(v).unwrap();
    assert_eq!(back, m);
    m
}

#[test]
fn every_store_method_parses() {
    let space = json!({"spaceId":"s","breakpoint":"lg"});
    let card = json!({"kind":"web","id":"c","url":"https://x"});
    let cases: Vec<(&str, Value)> = vec![
        ("store.profiles.list", Value::Null),
        ("store.profiles.create", json!({"name":"P","private":true})),
        ("store.profiles.rename", json!({"id":"p","name":"Q"})),
        ("store.profiles.delete", json!({"id":"p"})),
        ("store.spaces.list", json!({})),
        ("store.spaces.get", json!({"id":"s"})),
        ("store.spaces.create", json!({"space":{"name":"Trabajo"}})),
        ("store.spaces.update", json!({"id":"s","update":{"name":"N","wallpaper":null}})),
        ("store.spaces.reorder", json!({"ids":["a","b"]})),
        ("store.spaces.delete", json!({"id":"s"})),
        ("store.cards.list", json!({"spaceId":"s"})),
        ("store.cards.get", json!({"id":"c"})),
        ("store.cards.insert", json!({"spaceId":"s","card":card})),
        ("store.cards.update", json!({"card":card})),
        ("store.cards.moveToSpace", json!({"id":"c","spaceId":"t"})),
        ("store.cards.delete", json!({"id":"c"})),
        ("store.layouts.get", space.clone()),
        ("store.layouts.all", json!({"spaceId":"s"})),
        ("store.layouts.save", json!({"spaceId":"s","breakpoint":"xl","items":[{"i":"c","x":0,"y":0,"w":6,"h":4}]})),
        ("store.layouts.saveIfVersion", json!({"spaceId":"s","breakpoint":"sm","items":[],"expectedVersion":3})),
        ("store.layouts.delete", space),
        ("store.history.search", json!({"text":"wiki","limit":5})),
        ("store.history.heatmap", json!({"tzOffsetMinutes":60})),
        ("store.history.siteActivity", json!({"from":0,"limit":10})),
        ("store.history.deleteRange", json!({"profileId":"default"})),
        ("store.history.deleteUrl", json!({"url":"https://x"})),
        ("store.history.delete", json!({"id":4})),
        ("store.bookmarks.tree", json!({})),
        ("store.bookmarks.children", json!({"parentId":"f"})),
        ("store.bookmarks.search", json!({"text":"a"})),
        ("store.bookmarks.createFolder", json!({"title":"F"})),
        ("store.bookmarks.createBookmark", json!({"title":"B","url":"https://b","position":0})),
        ("store.bookmarks.update", json!({"id":"b","title":"T"})),
        ("store.bookmarks.move", json!({"id":"b","parentId":"f"})),
        ("store.bookmarks.delete", json!({"id":"b"})),
        ("store.bookmarks.import", json!({"items":[{"kind":"bookmark","title":"x","url":"https://x"}]})),
        ("store.downloads.list", json!({})),
        ("store.downloads.remove", json!({"id":"d"})),
        ("store.downloads.clearFinished", json!({})),
        ("store.permissions.list", json!({})),
        ("store.permissions.listOrigin", json!({"origin":"https://a"})),
        ("store.permissions.set", json!({"origin":"https://a","kind":"camera","decision":"allow"})),
        ("store.permissions.remove", json!({"origin":"https://a","kind":"camera"})),
        ("store.permissions.clearOrigin", json!({"origin":"https://a"})),
        ("store.widgetPackages.list", json!({})),
        ("store.widgetPackages.get", json!({"id":"w"})),
        ("store.widgetPackages.install", json!({"manifest":{"id":"w"},"installedPath":"C:\\w"})),
        ("store.widgetPackages.setEnabled", json!({"id":"w","enabled":false})),
        ("store.widgetPackages.uninstall", json!({"id":"w"})),
        ("store.widgetState.get", json!({"instanceId":"i","key":"k"})),
        ("store.widgetState.set", json!({"instanceId":"i","key":"k","value":[1,2]})),
        ("store.widgetState.delete", json!({"instanceId":"i","key":"k"})),
        ("store.widgetState.all", json!({"instanceId":"i"})),
        ("store.widgetState.clear", json!({"instanceId":"i"})),
        ("store.extensions.list", json!({})),
        ("store.extensions.add", json!({"id":"e","name":"E","path":"C:\\e"})),
        ("store.extensions.setEnabled", json!({"id":"e","enabled":true})),
        ("store.extensions.remove", json!({"id":"e"})),
        ("store.settings.get", json!({})),
        ("store.settings.set", json!({"settings":{}})),
        ("store.settings.update", json!({"patch":{"radius":12}})),
        ("store.settings.getKey", json!({"key":"k"})),
        ("store.settings.setKey", json!({"key":"k","value":true})),
        ("store.settings.removeKey", json!({"key":"k"})),
        ("store.session.load", json!({})),
        ("store.session.save", json!({"snapshot":{"spaces":[]}})),
        ("store.session.clear", json!({})),
        ("store.transfer.export", json!({"spaceIds":["s"]})),
        ("store.transfer.import", json!({"bundle":{"version":1,"spaces":[],"cards":[],"layouts":[]}})),
        ("store.loadState", json!({})),
        ("store.saveState", json!({"state":{"spaces":[]}})),
        ("store.exportBundle", json!({})),
        ("store.importBundle", json!({"bundle":{"version":1,"spaces":[],"cards":[],"layouts":[]}})),
        ("store.getActivityHeatmap", json!({"tzOffsetMinutes":-120})),
        ("store.respondPermission", json!({"requestId":"7","origin":"https://a","kind":"camera","allow":true,"remember":true})),
        ("store.broadcast", json!({"channel":"c","payload":null})),
    ];
    assert_eq!(cases.len(), STORE_METHOD_NAMES.len(), "every store method has a case");
    for (name, params) in cases {
        parse(name, params);
    }
}

#[test]
fn store_names_are_unique_and_namespaced() {
    let mut seen = std::collections::HashSet::new();
    for n in STORE_METHOD_NAMES {
        assert!(n.starts_with("store."), "{n}");
        assert!(seen.insert(*n), "duplicate {n}");
    }
}

#[test]
fn flattened_queries() {
    match parse("store.history.search", json!({"profileId":"p","text":"x","from":5})) {
        StoreMethod::HistorySearch(p) => {
            assert_eq!(p.profile_id.as_deref(), Some("p"));
            assert_eq!(p.query.text.as_deref(), Some("x"));
            assert_eq!(p.query.from, Some(5));
        }
        m => panic!("{m:?}"),
    }
    match parse("store.history.heatmap", json!({})) {
        StoreMethod::HistoryHeatmap(p) => assert_eq!(p.query.tz_offset_minutes, 0),
        m => panic!("{m:?}"),
    }
}

#[test]
fn store_parse_errors() {
    assert_eq!(StoreMethod::parse("store.nope", json!({})).unwrap_err().code, codes::UNKNOWN_METHOD);
    assert_eq!(StoreMethod::parse("store.cards.get", json!({})).unwrap_err().code, codes::BAD_PARAMS);
    assert_eq!(
        StoreMethod::parse("store.layouts.save", json!({"spaceId":"s","breakpoint":"xxl","items":[]})).unwrap_err().code,
        codes::BAD_PARAMS
    );
    // Through the generic entry point.
    assert_eq!(Method::parse("store.cards.get", json!({"id":"c"})).unwrap().name(), "store.cards.get");
}

#[test]
fn core_errors_map_to_their_codes() {
    let store = sl_core::Store::open_in_memory().unwrap();
    let e: RpcError = store.spaces().require("missing").unwrap_err().into();
    assert_eq!(e.code, "notFound");
    assert!(e.message.contains("missing"), "{}", e.message);
    let e: RpcError = store.history().add_duration(1, -5).unwrap_err().into();
    assert_eq!(e.code, "invalidInput");
    let e: RpcError = sl_core::Error::InvalidImport("x".into()).into();
    assert_eq!(e.code, "invalidImport");
    let e: RpcError = sl_core::Error::SchemaTooNew { found: 9, supported: 1 }.into();
    assert_eq!(e.code, "schemaTooNew");
}

#[test]
fn default_profile() {
    assert_eq!(profile_or_default(&None), sl_core::DEFAULT_PROFILE_ID);
    assert_eq!(profile_or_default(&Some("p".into())), "p");
}

/// Writes `bindings/StoreRpcMethods.ts` (+ every sl-core type it references) with
/// `bigint`-free numbers: sl-core timestamps and versions are JS numbers.
#[test]
fn export_store_bindings() {
    use ts_rs::TS;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bindings");
    let cfg = ts_rs::Config::new().with_large_int("number").with_out_dir(&dir);
    StoreRpcMethods::export_all(&cfg).expect("export StoreRpcMethods");
    let ts = std::fs::read_to_string(dir.join("StoreRpcMethods.ts")).unwrap();
    assert!(ts.contains("\"store.layouts.saveIfVersion\""), "{ts}");
    for f in ["HistoryEntry.ts", "Space.ts", "Card.ts", "SessionSnapshot.ts", "StoredDownloadState.ts"] {
        let body = std::fs::read_to_string(dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        assert!(!body.contains("bigint"), "{f} uses bigint:\n{body}");
    }
}

#[test]
fn respond_permission_request_id_is_a_u64() {
    let p = |id: Value| {
        StoreMethod::parse(
            "store.respondPermission",
            json!({"requestId":id,"origin":"https://a","kind":"camera","allow":true}),
        )
    };
    for (id, want) in [(json!(7), 7u64), (json!("42"), 42), (json!(u64::MAX), u64::MAX)] {
        let Ok(StoreMethod::RespondPermission(r)) = p(id.clone()) else { panic!("{id}") };
        assert_eq!(r.request_id_u64(), Some(want), "{id}");
        assert_eq!(r.request_id, json!(want), "normalized to a number");
    }
    for bad in [json!(-1), json!(1.5), json!(""), json!("1e3"), json!(" 7"), json!("99999999999999999999"), json!(null), json!({})] {
        let e = p(bad.clone()).unwrap_err();
        assert_eq!(e.code, codes::BAD_PARAMS, "{bad}");
    }
}
