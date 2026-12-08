use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use serde_json::json;
use sl_ipc::{
    EmptyParams, WidgetCardParams, WidgetCardSize, WidgetDeveloperModeParams, WidgetGrantParams, WidgetInstallParams,
    WidgetMessageParams, WidgetOpenParams, WidgetPermissionResponseParams,
};
use sl_widgets::{sign_package, write_slw};

use super::*;

struct NoNet;
impl NetIo for NoNet {
    fn resolve(&mut self, _: &str, _: u16) -> std::io::Result<Vec<std::net::IpAddr>> {
        Ok(vec!["10.0.0.1".parse().unwrap()])
    }
    fn send(&mut self, _: &HopRequest) -> Result<HopResponse, WRpcError> {
        panic!("must never connect");
    }
}

struct Fixture {
    dir: PathBuf,
    core: WidgetCore,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("sl-shell-widgets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let core = WidgetCore::new(CoreDeps {
        store,
        root: Some(dir.join("root").canonicalize().unwrap()),
        data_dir: Some(dir.join("data")),
        resources: Arc::default(),
        net: Box::new(NoNet),
        audio: Arc::default(),
        geo: Box::new(|| Ok(GeoPosition { latitude: 40.4, longitude: -3.7, accuracy_m: 50.0 })),
        system: Box::new(|| {
            Ok(SystemMetrics { cpu_percent: 33.5, ram_used_gb: 8.4, ram_total_gb: 16.0, ram_percent: 52.5, cores: 8 })
        }),
        fetch_pool: None,
    });
    Fixture { dir, core }
}

fn files(version: &str, extra: Option<(&str, Value)>) -> BTreeMap<String, Vec<u8>> {
    let mut m = json!({
        "id": "dev.test.w", "name": "Prueba", "version": version, "apiVersion": 1, "entry": "dist/index.js",
        "permissions": ["storage", "network:api.example.com", "geolocation?"],
        "size": {"default": [2, 2]},
        "settings": {"type": "object", "properties": {"units": {"enum": ["C", "F"], "default": "C"}}}
    });
    if let Some((k, v)) = extra {
        m[k] = v;
    }
    let mut f = BTreeMap::new();
    f.insert("manifest.json".to_owned(), serde_json::to_vec(&m).unwrap());
    f.insert("dist/index.js".to_owned(), b"export {};".to_vec());
    f
}

fn write_folder(dir: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (rel, bytes) in files {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
}

fn signed_slw(fx: &Fixture, name: &str, version: &str, key: &SigningKey) -> PathBuf {
    let mut f = files(version, None);
    sign_package(&mut f, key);
    let out = fx.dir.join(name);
    write_slw(&f, &out).unwrap();
    out
}

fn trust_dev_key(fx: &Fixture, key: &SigningKey) {
    let line = B64.encode(key.verifying_key().as_bytes());
    let path = fx.dir.join("data").join(DEV_KEYS_FILE);
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    text.push_str(&format!("# dev key\n{line}\n"));
    std::fs::write(path, text).unwrap();
}

fn install(fx: &mut Fixture, source: WidgetInstallSource, path: &Path) -> Result<Value, RpcError> {
    fx.core.handle(Method::WidgetsInstall(WidgetInstallParams { source, path: Some(path.to_string_lossy().into_owned()) }))
}

fn set_dev(fx: &mut Fixture, on: bool) {
    fx.core.handle(Method::WidgetsSetDeveloperMode(WidgetDeveloperModeParams { on })).unwrap();
}

#[test]
fn unsigned_folders_need_developer_mode() {
    let mut fx = fixture("unsigned");
    let src = fx.dir.join("src");
    write_folder(&src, &files("1.0.0", Some(("x-unknown", json!(1)))));
    let err = install(&mut fx, WidgetInstallSource::Folder, &src).unwrap_err();
    assert_eq!(err.code, "unsigned");
    set_dev(&mut fx, true);
    let info: WidgetPackageInfo = serde_json::from_value(install(&mut fx, WidgetInstallSource::Folder, &src).unwrap()).unwrap();
    assert_eq!(info.id, "dev.test.w");
    assert_eq!(info.signer, None, "unsigned developer package");
    assert_eq!(info.ignored_keys, vec!["x-unknown".to_owned()], "unknown keys ignored, reported");
    assert_eq!(info.default_settings, json!({"units":"C"}));
    assert!(fx.core.resources.read().unwrap().is_mounted("dev.test.w"));
    // Served with the mandatory CSP.
    let r = fx.core.resources.read().unwrap().resolve("GET", "starlight-widget://dev.test.w/dist/index.js");
    assert_eq!(r.status, 200);
    let out = fx.core.take_out();
    assert!(out.iter().any(|d| matches!(d, WDone::Event(Event::WidgetsChanged(_)))));
}

#[test]
fn slw_requires_a_trusted_signer_and_pins_it() {
    let mut fx = fixture("pin");
    let (a, b) = (SigningKey::from_bytes(&[1; 32]), SigningKey::from_bytes(&[2; 32]));
    let v1 = signed_slw(&fx, "v1.slw", "1.0.0", &a);
    // Unknown key: refused. Dev keys are only trusted in developer mode.
    assert_eq!(install(&mut fx, WidgetInstallSource::Slw, &v1).unwrap_err().code, "untrustedSigner");
    trust_dev_key(&fx, &a);
    trust_dev_key(&fx, &b);
    assert_eq!(install(&mut fx, WidgetInstallSource::Slw, &v1).unwrap_err().code, "untrustedSigner");
    set_dev(&mut fx, true);
    let info: WidgetPackageInfo = serde_json::from_value(install(&mut fx, WidgetInstallSource::Slw, &v1).unwrap()).unwrap();
    assert_eq!(info.signer.as_deref(), Some(B64.encode(a.verifying_key().as_bytes()).as_str()));
    assert_eq!(fx.core.pinned_signer("dev.test.w"), Some(a.verifying_key().to_bytes()));

    // Upgrade signed by another (even trusted) key: refused, files untouched.
    let v2b = signed_slw(&fx, "v2b.slw", "2.0.0", &b);
    assert_eq!(install(&mut fx, WidgetInstallSource::Slw, &v2b).unwrap_err().code, "signerMismatch");
    // Unsigned folder over a signed install: refused even in developer mode.
    let src = fx.dir.join("src");
    write_folder(&src, &files("2.0.0", None));
    assert_eq!(install(&mut fx, WidgetInstallSource::Folder, &src).unwrap_err().code, "signerMismatch");
    let state = fx.core.list_state();
    assert_eq!(state.packages[0].version, "1.0.0");

    // Same key: accepted — even with developer mode off (the pinned key is trusted for its id).
    set_dev(&mut fx, false);
    let v2 = signed_slw(&fx, "v2.slw", "2.0.0", &a);
    install(&mut fx, WidgetInstallSource::Slw, &v2).unwrap();
    assert_eq!(fx.core.list_state().packages[0].version, "2.0.0");

    // Uninstall forgets the pin.
    fx.core.handle(Method::WidgetsUninstall(sl_ipc::WidgetIdParams { id: "dev.test.w".into() })).unwrap();
    assert_eq!(fx.core.pinned_signer("dev.test.w"), None);
    assert!(fx.core.list_state().packages.is_empty());
    assert!(!fx.dir.join("root").join("dev.test.w").exists(), "files removed");
}

fn open(fx: &mut Fixture, card: &str) -> Value {
    fx.core
        .handle(Method::WidgetOpen(WidgetOpenParams {
            card_id: card.into(),
            widget_id: "dev.test.w".into(),
            size: WidgetCardSize { w: 2, h: 2, width_px: 300.0, height_px: 300.0 },
            theme: [("accent".to_owned(), "#2F66F5".to_owned()), ("bad key".to_owned(), "x".to_owned())].into(),
            settings: json!({"units":"F"}),
            profile_id: None,
            private: None,
        }))
        .unwrap()
}

fn msg(fx: &mut Fixture, card: &str, m: Value) -> Value {
    fx.core.handle(Method::WidgetMessage(WidgetMessageParams { card_id: card.into(), message: m })).unwrap()
}

#[test]
fn broker_over_ipc_with_permission_prompt() {
    let mut fx = fixture("broker");
    let src = fx.dir.join("src");
    write_folder(&src, &files("1.0.0", None));
    set_dev(&mut fx, true);
    install(&mut fx, WidgetInstallSource::Folder, &src).unwrap();
    fx.core.take_out();

    let ready = open(&mut fx, "card-1");
    assert_eq!(ready["type"], "ready");
    assert_eq!(ready["instanceId"], "card-1", "the instance id is the card id from the binding");
    assert_eq!(ready["settings"], json!({"units":"F"}));
    assert_eq!(ready["theme"], json!({"accent":"#2F66F5"}), "invalid theme tokens dropped");

    assert_eq!(msg(&mut fx, "card-1", json!({"type":"hello","sdkVersion":"0.1.0","protocol":1})), Value::Null);
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":1,"method":"storage.set","params":{"key":"k","value":[1,2]}}));
    assert_eq!(r["type"], "result");
    assert!(r.get("error").is_none(), "{r}");
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":2,"method":"storage.get","params":{"key":"k"}}));
    assert_eq!(r["value"], json!([1, 2]));
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":3,"method":"settings.get"}));
    assert_eq!(r["value"], json!({"units":"F"}));
    // net.fetch to a host resolving to a private address never reaches the transport.
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":4,"method":"net.fetch","params":{"url":"https://api.example.com/x"}}));
    assert_eq!(r["error"]["code"], "networkBlocked");
    // Optional permission: needs a prompt.
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":5,"method":"geo.current"}));
    assert_eq!(r["error"]["code"], "permissionRequired");
    assert_eq!(msg(&mut fx, "card-1", json!({"type":"call","id":6,"method":"permissions.request","params":{"permission":"geolocation"}})), Value::Null);
    let prompt = fx
        .core
        .take_out()
        .into_iter()
        .find_map(|d| match d {
            WDone::Event(Event::WidgetPermission(p)) => Some(p),
            _ => None,
        })
        .expect("prompt event");
    assert_eq!((prompt.card_id.as_str(), prompt.permission.as_str(), prompt.widget_name.as_str()), ("card-1", "geolocation", "Prueba"));
    assert!(prompt.request_id > WIDGET_PROMPT_ID_BASE, "never collides with tile.permission ids");

    // Another card cannot answer it.
    let wrong = WidgetPermissionResponseParams { card_id: "card-2".into(), request_id: prompt.request_id, granted: true };
    assert_eq!(fx.core.handle(Method::WidgetPermissionResponse(wrong)).unwrap_err().code, codes::NOT_FOUND);
    let ok = WidgetPermissionResponseParams { card_id: "card-1".into(), request_id: prompt.request_id, granted: true };
    fx.core.handle(Method::WidgetPermissionResponse(ok.clone())).unwrap();
    let out = fx.core.take_out();
    let answered = out.iter().any(|d| {
        matches!(d, WDone::Event(Event::WidgetMessage(m)) if m.card_id == "card-1" && m.message["id"] == 6 && m.message["value"]["granted"] == true)
    });
    assert!(answered, "the pending permissions.request is answered over the port");
    assert_eq!(fx.core.handle(Method::WidgetPermissionResponse(ok)).unwrap_err().code, codes::NOT_FOUND, "one answer only");
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":7,"method":"geo.current"}));
    assert_eq!(r["value"]["latitude"], 40.4);
    // The grant is persisted and visible to Settings.
    let state = fx.core.list_state();
    assert!(state.packages[0].permissions.iter().any(|p| p.permission == "geolocation" && p.granted));

    // Revoke from Settings → the open instance is told.
    fx.core
        .handle(Method::WidgetsSetGrant(WidgetGrantParams { id: "dev.test.w".into(), permission: "geolocation".into(), granted: false }))
        .unwrap();
    assert!(fx.core.take_out().iter().any(|d| matches!(d, WDone::Event(Event::WidgetMessage(m)) if m.message["name"] == "permissions")));
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":8,"method":"geo.current"}));
    assert_eq!(r["error"]["code"], "permissionRequired");

    // Toast / openUrl become UI events tagged with the card.
    msg(&mut fx, "card-1", json!({"type":"call","id":9,"method":"ui.toast","params":{"message":"Hola"}}));
    msg(&mut fx, "card-1", json!({"type":"call","id":10,"method":"ui.openUrl","params":{"url":"https://example.com/"}}));
    let out = fx.core.take_out();
    assert!(out.iter().any(|d| matches!(d, WDone::Event(Event::WidgetToast(t)) if t.card_id == "card-1" && t.message == "Hola")));
    assert!(out.iter().any(|d| matches!(d, WDone::Event(Event::WidgetOpenUrl(u)) if u.url == "https://example.com/")));
    // Undeclared `system` permission is denied.
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":12,"method":"system.metrics"}));
    assert_eq!(r["error"]["code"], "permissionDenied");

    // Closed: calls fail; disabled: cannot be opened; list works.
    fx.core.handle(Method::WidgetClose(WidgetCardParams { card_id: "card-1".into() })).unwrap();
    let r = msg(&mut fx, "card-1", json!({"type":"call","id":11,"method":"storage.keys"}));
    assert_eq!(r["error"]["code"], "notReady");
    fx.core.handle(Method::WidgetsSetEnabled(sl_ipc::WidgetEnabledParams { id: "dev.test.w".into(), enabled: false })).unwrap();
    assert!(!fx.core.resources.read().unwrap().is_mounted("dev.test.w"));
    assert!(fx
        .core
        .handle(Method::WidgetOpen(WidgetOpenParams {
            card_id: "card-1".into(),
            widget_id: "dev.test.w".into(),
            size: WidgetCardSize { w: 1, h: 1, width_px: 1.0, height_px: 1.0 },
            theme: BTreeMap::new(),
            settings: Value::Null,
            profile_id: None,
            private: None,
        }))
        .is_err());
    let list: WidgetsState = serde_json::from_value(fx.core.handle(Method::WidgetsList(EmptyParams {})).unwrap()).unwrap();
    assert!(!list.packages[0].enabled);
}

#[test]
fn host_owned_settings_are_reserved() {
    assert!(is_host_setting(SIGNERS_KEY) && is_host_setting(GRANTS_KEY) && is_host_setting(DEV_MODE_KEY));
    assert!(!is_host_setting("ui.state") && !is_host_setting("adblockEnabled"));
}

#[test]
fn schema_defaults_from_manifest() {
    let s = json!({"type":"object","properties":{"a":{"default":1},"b":{"type":"string"},"c":{"default":"x"}}});
    assert_eq!(schema_defaults(Some(&s)), json!({"a":1,"c":"x"}));
    assert_eq!(schema_defaults(None), json!({}));
}

fn open_in(fx: &mut Fixture, card: &str, profile: Option<&str>, private: bool) -> Value {
    fx.core
        .handle(Method::WidgetOpen(WidgetOpenParams {
            card_id: card.into(),
            widget_id: "dev.test.w".into(),
            size: WidgetCardSize { w: 2, h: 2, width_px: 300.0, height_px: 300.0 },
            theme: BTreeMap::new(),
            settings: json!({}),
            profile_id: profile.map(str::to_owned),
            private: Some(private),
        }))
        .unwrap()
}

#[test]
fn previews_are_read_only_and_browser_data_is_profile_scoped() {
    let mut fx = fixture("preview");
    let src = fx.dir.join("src");
    write_folder(&src, &files("1.0.0", Some(("permissions", json!(["storage", "history", "downloads"])))));
    set_dev(&mut fx, true);
    install(&mut fx, WidgetInstallSource::Folder, &src).unwrap();
    {
        let s = fx.core.store.lock().unwrap();
        s.profiles().ensure("work", "Trabajo", false).unwrap();
        let visit = |url: &str| sl_core::NewVisit {
            url: url.into(),
            title: None,
            visit_time: 1000,
            transition: sl_core::Transition::Link,
        };
        s.history().add(sl_core::DEFAULT_PROFILE_ID, &visit("https://personal.example/")).unwrap();
        s.history().add("work", &visit("https://work.example/")).unwrap();
    }

    // Gallery preview: storage is read-only, no UI side effects.
    open_in(&mut fx, "preview-dev.test.w", None, false);
    let r = msg(&mut fx, "preview-dev.test.w", json!({"type":"call","id":1,"method":"storage.set","params":{"key":"k","value":1}}));
    assert_eq!(r["error"]["code"], "permissionDenied", "{r}");
    let r = msg(&mut fx, "preview-dev.test.w", json!({"type":"call","id":2,"method":"storage.get","params":{"key":"k"}}));
    assert_eq!(r["value"], Value::Null);
    let r = msg(&mut fx, "preview-dev.test.w", json!({"type":"call","id":3,"method":"ui.toast","params":{"message":"x"}}));
    assert_eq!(r["error"]["code"], "permissionDenied");
    assert!(fx.core.take_out().iter().all(|d| !matches!(d, WDone::Event(Event::WidgetToast(_)))));

    // History follows the profile of the widget space; private spaces see nothing.
    let urls = |fx: &mut Fixture, card: &str| -> Vec<String> {
        let r = msg(fx, card, json!({"type":"call","id":9,"method":"browser.history.search","params":{}}));
        r["value"].as_array().unwrap().iter().map(|h| h["url"].as_str().unwrap().to_owned()).collect()
    };
    open_in(&mut fx, "c-personal", None, false);
    open_in(&mut fx, "c-work", Some("work"), false);
    open_in(&mut fx, "c-private", Some("work"), true);
    assert_eq!(urls(&mut fx, "c-personal"), vec!["https://personal.example/"]);
    assert_eq!(urls(&mut fx, "c-work"), vec!["https://work.example/"]);
    assert!(urls(&mut fx, "c-private").is_empty());
    let r = msg(&mut fx, "c-private", json!({"type":"call","id":10,"method":"browser.downloads.list","params":{}}));
    assert_eq!(r["value"], json!([]));
    // A real card still writes.
    let r = msg(&mut fx, "c-work", json!({"type":"call","id":11,"method":"storage.set","params":{"key":"k","value":1}}));
    assert!(r.get("error").is_none(), "{r}");

    // A6: private instance storage stays ephemeral in memory and never touches SQLite.
    let r = msg(&mut fx, "c-private", json!({"type":"call","id":12,"method":"storage.set","params":{"key":"secret","value":"v"}}));
    assert!(r.get("error").is_none(), "{r}");
    let r = msg(&mut fx, "c-private", json!({"type":"call","id":13,"method":"storage.get","params":{"key":"secret"}}));
    assert_eq!(r["value"], "v");
    let r = msg(&mut fx, "c-private", json!({"type":"call","id":14,"method":"storage.keys"}));
    assert_eq!(r["value"], json!(["secret"]));
    let r = msg(&mut fx, "c-private", json!({"type":"call","id":15,"method":"storage.delete","params":{"key":"secret"}}));
    assert!(r.get("error").is_none(), "{r}");
    let r = msg(&mut fx, "c-private", json!({"type":"call","id":16,"method":"storage.get","params":{"key":"secret"}}));
    assert_eq!(r["value"], Value::Null);
    // Re-set in private, then verify SQLite `widget_state` has zero rows for `c-private`.
    msg(&mut fx, "c-private", json!({"type":"call","id":17,"method":"storage.set","params":{"key":"ephem","value":42}}));
    {
        let s = fx.core.store.lock().unwrap();
        assert!(s.widget_state().all("c-private").unwrap().is_empty(), "private storage must never touch SQLite");
    }
}

#[test]
fn audio_is_profile_scoped_and_blocked_for_private_and_preview() {
    let mut fx = fixture("audio");
    let src = fx.dir.join("src");
    write_folder(&src, &files("1.0.0", Some(("permissions", json!(["audio"])))));
    set_dev(&mut fx, true);
    install(&mut fx, WidgetInstallSource::Folder, &src).unwrap();
    {
        let s = fx.core.store.lock().unwrap();
        s.profiles().ensure("work", "Trabajo", false).unwrap();
    }
    {
        let mut map = fx.core.host.audio.lock().unwrap();
        map.insert(
            "t-personal".into(),
            AudioEntry {
                profile_id: sl_core::DEFAULT_PROFILE_ID.into(),
                tile: AudioTile { tile_id: "t-personal".into(), title: "Music".into(), muted: false, playing: true },
            },
        );
        map.insert(
            "t-work".into(),
            AudioEntry {
                profile_id: "work".into(),
                tile: AudioTile { tile_id: "t-work".into(), title: "Meet".into(), muted: false, playing: true },
            },
        );
    }

    open_in(&mut fx, "w-personal", None, false);
    open_in(&mut fx, "w-work", Some("work"), false);
    open_in(&mut fx, "w-private", Some("work"), true);
    open_in(&mut fx, "preview-dev.test.w", None, false);

    let list_personal = msg(&mut fx, "w-personal", json!({"type":"call","id":1,"method":"browser.audio.list"}));
    assert_eq!(list_personal["value"].as_array().unwrap().len(), 1);
    assert_eq!(list_personal["value"][0]["tileId"], "t-personal");

    let list_work = msg(&mut fx, "w-work", json!({"type":"call","id":2,"method":"browser.audio.list"}));
    assert_eq!(list_work["value"].as_array().unwrap().len(), 1);
    assert_eq!(list_work["value"][0]["tileId"], "t-work");

    // Cross-profile audio control is rejected.
    let cross = msg(&mut fx, "w-personal", json!({"type":"call","id":3,"method":"browser.audio.control","params":{"tileId":"t-work","action":"mute"}}));
    assert_eq!(cross["error"]["code"], "notFound");

    // Same-profile audio control succeeds.
    let ok = msg(&mut fx, "w-work", json!({"type":"call","id":4,"method":"browser.audio.control","params":{"tileId":"t-work","action":"mute"}}));
    assert!(ok.get("error").is_none(), "{ok}");

    // Private and preview instances see nothing and cannot control audio.
    for card in ["w-private", "preview-dev.test.w"] {
        let l = msg(&mut fx, card, json!({"type":"call","id":5,"method":"browser.audio.list"}));
        assert_eq!(l["value"], json!([]), "{card}");
        let c = msg(&mut fx, card, json!({"type":"call","id":6,"method":"browser.audio.control","params":{"tileId":"t-work","action":"mute"}}));
        assert_eq!(c["error"]["code"], "permissionDenied", "{card}: {c}");
    }
}

#[test]
fn declarative_cards_are_served_with_inlined_images() {
    let mut fx = fixture("declarative");
    let src = fx.dir.join("src");
    let manifest = json!({"id":"dev.decl","name":"Decl","version":"1.0.0","apiVersion":1,"kind":"declarative","card":"card.json"});
    let card = json!({"version":1,"title":"Hola","body":[
        {"type":"text","text":"Hola"},
        {"type":"image","src":"img/logo.png","alt":"Logo"},
        {"type":"image","src":"missing.png","alt":"X"}
    ]});
    let mut f = BTreeMap::new();
    f.insert("manifest.json".to_owned(), serde_json::to_vec(&manifest).unwrap());
    f.insert("card.json".to_owned(), serde_json::to_vec(&card).unwrap());
    f.insert("img/logo.png".to_owned(), vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10]);
    write_folder(&src, &f);
    set_dev(&mut fx, true);
    install(&mut fx, WidgetInstallSource::Folder, &src).unwrap();
    let got = fx.core.handle(Method::WidgetsCard(sl_ipc::WidgetIdParams { id: "dev.decl".into() })).unwrap();
    assert_eq!(got["title"], "Hola");
    assert!(got["body"][1]["src"].as_str().unwrap().starts_with("data:image/png;base64,"), "{got}");
    assert_eq!(got["body"][2]["src"], "missing.png", "unservable paths are left for the UI placeholder");
    assert_eq!(fx.core.list_state().packages[0].kind, "declarative");
    let err = fx.core.handle(Method::WidgetsCard(sl_ipc::WidgetIdParams { id: "nope".into() })).unwrap_err();
    assert_eq!(err.code, codes::NOT_FOUND);
}

mod pool {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use super::*;
    use crate::widget_pool::{Deliver, FetchPool, NetFactory};

    /// Public DNS answer; `slow.example.com` blocks until released.
    struct GateNet {
        gate: Arc<Mutex<Receiver<()>>>,
    }
    impl NetIo for GateNet {
        fn resolve(&mut self, _: &str, _: u16) -> std::io::Result<Vec<std::net::IpAddr>> {
            Ok(vec!["93.184.216.34".parse().unwrap()])
        }
        fn send(&mut self, req: &HopRequest) -> Result<HopResponse, WRpcError> {
            if req.host == "slow.example.com" {
                let _ = self.gate.lock().unwrap().recv_timeout(Duration::from_secs(10));
            }
            Ok(HopResponse { status: 200, headers: vec![], body: req.host.as_bytes().to_vec(), truncated: false })
        }
    }

    #[test]
    fn one_slow_widget_never_blocks_the_others() {
        let mut broker = sl_widgets::Broker::default();
        for (id, host) in [("dev.slow", "slow.example.com"), ("dev.fast", "fast.example.com")] {
            broker
                .register_widget(&json!({"id":id,"name":id,"version":"1.0.0","apiVersion":1,"entry":"a.js",
                    "permissions":[format!("network:{host}")]}))
                .unwrap();
            let size = sl_widgets::rpc::WidgetSize { w: 1, h: 1, width_px: 1.0, height_px: 1.0 };
            broker.open_instance(id, &format!("card-{id}"), size, BTreeMap::new(), json!({})).unwrap();
        }
        let (release, gate): (Sender<()>, Receiver<()>) = channel();
        let gate = Arc::new(Mutex::new(gate));
        let factory: NetFactory = Arc::new(move || Box::new(GateNet { gate: gate.clone() }) as Box<dyn NetIo + Send>);
        let (tx, rx) = channel::<(String, Value)>();
        let tx = Mutex::new(tx);
        let deliver: Deliver = Arc::new(move |card, msg| {
            let _ = tx.lock().unwrap().send((card, serde_json::to_value(&msg).unwrap()));
        });
        let pool = FetchPool::new(3, factory, deliver);
        // Three slow fetches of one widget (at most two run at a time) ...
        for id in 1..=3 {
            let job = broker.begin_fetch("card-dev.slow", id, Some(json!({"url":"https://slow.example.com/x"}))).unwrap();
            pool.submit("card-dev.slow", job);
        }
        // ... and the other widget is still served at once.
        let job = broker.begin_fetch("card-dev.fast", 7, Some(json!({"url":"https://fast.example.com/x"}))).unwrap();
        pool.submit("card-dev.fast", job);
        let (card, m) = rx.recv_timeout(Duration::from_secs(5)).expect("fast widget answered while slow ones block");
        assert_eq!(card, "card-dev.fast");
        assert_eq!((m["id"].as_u64(), m["value"]["status"].as_u64()), (Some(7), Some(200)), "{m}");
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "slow fetches still pending");
        for _ in 0..3 {
            release.send(()).unwrap();
        }
        let mut slow: Vec<u64> =
            (0..3).map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap().1["id"].as_u64().unwrap()).collect();
        slow.sort();
        assert_eq!(slow, vec![1, 2, 3]);
        // Authorization still happens on the broker: undeclared hosts never reach the pool.
        let err = broker.begin_fetch("card-dev.fast", 8, Some(json!({"url":"https://slow.example.com/x"}))).unwrap_err();
        assert_eq!(err.code, sl_widgets::ErrorCode::PermissionDenied);
    }
}

#[test]
fn system_metrics_over_ipc_with_permission() {
    let mut fx = fixture("sys-ipc");
    let src = fx.dir.join("src");
    let mut f = files("1.0.0", None);
    f.insert(
        "manifest.json".to_owned(),
        serde_json::to_vec(&json!({
            "id": "dev.test.w", "name": "Monitor", "version": "1.0.0", "apiVersion": 1, "entry": "dist/index.js",
            "permissions": ["system"], "size": {"default": [2, 2]}
        }))
        .unwrap(),
    );
    write_folder(&src, &f);
    set_dev(&mut fx, true);
    install(&mut fx, WidgetInstallSource::Folder, &src).unwrap();
    open(&mut fx, "card-sys");
    let r = msg(&mut fx, "card-sys", json!({"type":"call","id":1,"method":"system.metrics"}));
    assert_eq!(r["value"], json!({"cpuPercent": 33.5, "ramUsedGb": 8.4, "ramTotalGb": 16.0, "ramPercent": 52.5, "cores": 8}));
}

#[test]
fn system_metrics_returns_real_values() {
    let mut sampler = crate::sysmetrics::SystemMetricsSampler::new();
    let m = sampler.sample().unwrap();
    assert!((0.0..=100.0).contains(&m.cpu_percent), "cpu_percent={}", m.cpu_percent);
    assert!(m.ram_total_gb > 0.0, "ram_total_gb={}", m.ram_total_gb);
    assert!((0.0..=m.ram_total_gb + 0.1).contains(&m.ram_used_gb), "ram_used_gb={}", m.ram_used_gb);
    assert!((0.0..=100.0).contains(&m.ram_percent), "ram_percent={}", m.ram_percent);
    assert!(m.cores >= 1, "cores={}", m.cores);
}
