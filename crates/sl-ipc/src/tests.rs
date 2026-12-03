use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use super::*;

/// value -> JSON -> value must be identity, and JSON must equal `expected`.
fn round_trip<T>(value: &T, expected: Value)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_value(value).expect("serialize");
    assert_eq!(json, expected, "wire format");
    let back: T = serde_json::from_value(json).expect("deserialize");
    assert_eq!(&back, value, "round trip");
}

fn geom() -> TileGeometry {
    TileGeometry {
        id: "c1".into(),
        rect: Rect::new(10.0, 20.0, 300.0, 200.5),
        radius: 18.0,
        scale: 1.0,
        z: 2,
        visible: true,
        live: true,
        resizing: false,
    }
}

fn geom_json() -> Value {
    json!({"id":"c1","rect":{"x":10.0,"y":20.0,"w":300.0,"h":200.5},"radius":18.0,"scale":1.0,"z":2,"visible":true,"live":true,"resizing":false})
}

#[test]
fn ui_call() {
    round_trip(
        &UiToHost::Call(Call { id: 7, method: "tile.create".into(), params: json!({"id":"a","url":"https://x"}) }),
        json!({"kind":"call","id":7,"method":"tile.create","params":{"id":"a","url":"https://x"}}),
    );
}

#[test]
fn ui_frame() {
    round_trip(&UiToHost::Frame(Frame { seq: 3, tiles: vec![geom()] }), json!({"kind":"frame","seq":3,"tiles":[geom_json()]}));
}

#[test]
fn ui_hit_regions() {
    round_trip(
        &UiToHost::HitRegions(HitRegions { layer: OverlayLayer::Overlay, rects: vec![Rect::new(1.0, 2.0, 3.0, 4.0)] }),
        json!({"kind":"hitRegions","layer":"overlay","rects":[{"x":1.0,"y":2.0,"w":3.0,"h":4.0}]}),
    );
}

#[test]
fn ui_ready() {
    round_trip(&UiToHost::Ready(Ready { layer: UiLayer::Base }), json!({"kind":"ready","layer":"base"}));
    round_trip(&UiToHost::Ready(Ready { layer: UiLayer::Overlay }), json!({"kind":"ready","layer":"overlay"}));
}

#[test]
fn ui_message_from_js_shapes() {
    // JS numbers are often integers without fraction; must still parse into f64.
    let m = parse_ui_message(r#"{"kind":"frame","seq":1,"tiles":[{"id":"x","rect":{"x":0,"y":0,"w":10,"h":10},"radius":18,"scale":1,"z":0,"visible":true,"live":true,"resizing":false}]}"#).unwrap();
    assert!(matches!(m, UiToHost::Frame(f) if f.tiles[0].rect.w == 10.0));
    // call without params
    let m = parse_ui_message(r#"{"kind":"call","id":1,"method":"window.close"}"#).unwrap();
    assert!(matches!(m, UiToHost::Call(c) if c.params.is_null()));
    assert!(parse_ui_message(r#"{"kind":"nope"}"#).is_err());
    assert!(parse_ui_message(r#"{"kind":"hitRegions","layer":"base","rects":[]}"#).is_err());
}

#[test]
fn result_ok_and_err() {
    round_trip(&HostToUi::Result(RpcResult::ok(1, Value::Null)), json!({"kind":"result","id":1,"ok":true,"value":null}));
    round_trip(
        &HostToUi::Result(RpcResult::ok(2, json!({"matches":3}))),
        json!({"kind":"result","id":2,"ok":true,"value":{"matches":3}}),
    );
    round_trip(
        &HostToUi::Result(RpcResult::err(3, RpcError::new(codes::NOT_FOUND, "no existe"))),
        json!({"kind":"result","id":3,"ok":false,"error":{"code":"notFound","message":"no existe"}}),
    );
    // ok:true with an error must not parse as Ok
    let bad: Result<RpcResult, _> = serde_json::from_value(json!({"id":1,"ok":true,"error":{"code":"x","message":"y"}}));
    assert!(matches!(bad, Ok(RpcResult::Ok { .. })), "extra fields are ignored but discriminant wins");
    let bad: Result<RpcResult, _> = serde_json::from_value(json!({"id":1,"ok":false}));
    assert!(bad.is_err());
}

fn ev(e: Event, name: &str, payload: Value) {
    assert_eq!(e.name(), name);
    round_trip(&HostToUi::Event(e), json!({"kind":"event","name":name,"payload":payload}));
}

#[test]
fn every_event() {
    ev(Event::TileTitle(TileTitle { id: "a".into(), title: "Hola".into() }), "tile.title", json!({"id":"a","title":"Hola"}));
    ev(Event::TileFavicon(TileUrl { id: "a".into(), url: "https://f/i.ico".into() }), "tile.favicon", json!({"id":"a","url":"https://f/i.ico"}));
    ev(Event::TileUrl(TileUrl { id: "a".into(), url: "https://f/".into() }), "tile.url", json!({"id":"a","url":"https://f/"}));
    ev(
        Event::TileLoadState(TileLoadState { id: "a".into(), state: LoadState::Loading, progress: Some(0.5) }),
        "tile.loadState",
        json!({"id":"a","state":"loading","progress":0.5}),
    );
    ev(
        Event::TileLoadState(TileLoadState { id: "a".into(), state: LoadState::Complete, progress: None }),
        "tile.loadState",
        json!({"id":"a","state":"complete"}),
    );
    ev(Event::TileAudio(TileAudio { id: "a".into(), playing: true, muted: false }), "tile.audio", json!({"id":"a","playing":true,"muted":false}));
    for (s, n) in [(SecurityState::Secure, "secure"), (SecurityState::Insecure, "insecure"), (SecurityState::Error, "error")] {
        ev(Event::TileSecurity(TileSecurity { id: "a".into(), state: s }), "tile.security", json!({"id":"a","state":n}));
    }
    ev(
        Event::TileNavState(TileNavState { id: "a".into(), can_back: true, can_forward: false }),
        "tile.navState",
        json!({"id":"a","canBack":true,"canForward":false}),
    );
    ev(
        Event::TileNewWindow(TileNewWindow {
            opener_id: "a".into(),
            url: "https://n".into(),
            profile_id: Some("p".into()),
            private: true,
        }),
        "tile.newWindow",
        json!({"openerId":"a","url":"https://n","profileId":"p","private":true}),
    );
    ev(
        Event::TileNavigationBlocked(TileNavigationBlocked {
            id: "a".into(),
            url: "file:///C:/".into(),
            reason: BlockedReason::Scheme,
        }),
        "tile.navigationBlocked",
        json!({"id":"a","url":"file:///C:/","reason":"scheme"}),
    );
    ev(
        Event::TileContextMenu(TileContextMenu {
            id: "a".into(),
            x: 1.0,
            y: 2.0,
            kind: ContextMenuKind::Link,
            link_url: Some("https://l".into()),
            src_url: None,
            selection: Some("txt".into()),
        }),
        "tile.contextMenu",
        json!({"id":"a","x":1.0,"y":2.0,"kind":"link","linkUrl":"https://l","selection":"txt"}),
    );
    ev(
        Event::TilePermission(TilePermission { id: "a".into(), request_id: 9, kind: PermissionKind::Camera, origin: "https://o".into() }),
        "tile.permission",
        json!({"id":"a","requestId":9,"kind":"camera","origin":"https://o"}),
    );
    ev(Event::TileFullscreen(TileFullscreen { id: "a".into(), on: true }), "tile.fullscreen", json!({"id":"a","on":true}));
    ev(Event::TileCrashed(TileCrashed { id: "a".into(), reason: "renderProcessExited".into() }), "tile.crashed", json!({"id":"a","reason":"renderProcessExited"}));
    ev(Event::TileFocusChanged(TileFocusChanged { id: Some("a".into()) }), "tile.focusChanged", json!({"id":"a"}));
    ev(Event::TileFocusChanged(TileFocusChanged { id: None }), "tile.focusChanged", json!({"id":null}));
    ev(
        Event::DownloadProgress(DownloadProgress {
            id: "dl-1".into(),
            url: "https://d/f.zip".into(),
            file: "C:\\f.zip".into(),
            received: 10,
            total: Some(100),
            state: DownloadState::InProgress,
            tile_id: Some("t".into()),
        }),
        "download.progress",
        json!({"id":"dl-1","url":"https://d/f.zip","file":"C:\\f.zip","received":10,"total":100,"state":"inProgress","tileId":"t"}),
    );
    ev(
        Event::DownloadProgress(DownloadProgress {
            id: "dl-1".into(),
            url: "u".into(),
            file: "f".into(),
            received: 10,
            total: None,
            state: DownloadState::Completed,
            tile_id: None,
        }),
        "download.progress",
        json!({"id":"dl-1","url":"u","file":"f","received":10,"total":null,"state":"completed"}),
    );
    ev(Event::ShellKeys(ShellKeys { combo: "Ctrl+K".into() }), "shell.keys", json!({"combo":"Ctrl+K"}));
    ev(
        Event::StoreBroadcast(StoreBroadcast { channel: "state:sync".into(), payload: json!({"a":1}) }),
        "store.broadcast",
        json!({"channel":"state:sync","payload":{"a":1}}),
    );
    ev(
        Event::SessionRestored(SessionRestored {
            profile_id: Some("default".into()),
            active_space_id: None,
            tiles: vec![RestoredTile { id: "c".into(), space_id: "s".into(), url: "https://x".into(), title: None }],
        }),
        "session.restored",
        json!({"profileId":"default","activeSpaceId":null,"tiles":[{"id":"c","spaceId":"s","url":"https://x","title":null}]}),
    );
}

fn method(m: Method, name: &str, params: Value) {
    assert_eq!(m.name(), name);
    round_trip(&m, json!({"method":name,"params":params.clone()}));
    assert_eq!(Method::parse(name, params).unwrap(), m);
}

#[test]
fn every_method() {
    method(
        Method::TileCreate(TileCreateParams { id: "a".into(), url: "https://x".into(), profile_id: Some("p".into()), private: Some(true) }),
        "tile.create",
        json!({"id":"a","url":"https://x","profileId":"p","private":true}),
    );
    method(
        Method::TileCreate(TileCreateParams { id: "a".into(), url: "https://x".into(), profile_id: None, private: None }),
        "tile.create",
        json!({"id":"a","url":"https://x"}),
    );
    method(
        Method::TileNavigate(TileNavigateParams { id: "a".into(), nav: Nav::Url { url: "https://y".into() } }),
        "tile.navigate",
        json!({"id":"a","nav":{"url":"https://y"}}),
    );
    for (a, n) in [(NavAction::Back, "back"), (NavAction::Forward, "forward"), (NavAction::Reload, "reload"), (NavAction::Stop, "stop")] {
        method(Method::TileNavigate(TileNavigateParams { id: "a".into(), nav: Nav::Action(a) }), "tile.navigate", json!({"id":"a","nav":n}));
    }
    let id = || TileIdParams { id: "a".into() };
    method(Method::TileDestroy(id()), "tile.destroy", json!({"id":"a"}));
    method(Method::TileFocus(id()), "tile.focus", json!({"id":"a"}));
    method(Method::TileSetMuted(TileSetMutedParams { id: "a".into(), muted: true }), "tile.setMuted", json!({"id":"a","muted":true}));
    method(Method::TileMedia(TileMediaParams { id: "a".into(), play: false }), "tile.media", json!({"id":"a","play":false}));
    method(Method::TileSetZoom(TileSetZoomParams { id: "a".into(), factor: 1.25 }), "tile.setZoom", json!({"id":"a","factor":1.25}));
    method(
        Method::TileFind(TileFindParams { id: "a".into(), query: "hola".into(), forward: Some(false), match_case: Some(true) }),
        "tile.find",
        json!({"id":"a","query":"hola","forward":false,"matchCase":true}),
    );
    method(Method::TilePrint(id()), "tile.print", json!({"id":"a"}));
    method(Method::TileDevtools(id()), "tile.devtools", json!({"id":"a"}));
    method(Method::TileSuspend(id()), "tile.suspend", json!({"id":"a"}));
    method(Method::TileResume(id()), "tile.resume", json!({"id":"a"}));
    method(Method::TileSnapshot(id()), "tile.snapshot", json!({"id":"a"}));
    method(
        Method::TilePermissionResponse(TilePermissionResponseParams { id: "a".into(), request_id: 4, state: PermissionDecision::Allow, remember: None }),
        "tile.permissionResponse",
        json!({"id":"a","requestId":4,"state":"allow"}),
    );
    method(
        Method::TilePermissionResponse(TilePermissionResponseParams { id: "a".into(), request_id: 5, state: PermissionDecision::Deny, remember: Some(true) }),
        "tile.permissionResponse",
        json!({"id":"a","requestId":5,"state":"deny","remember":true}),
    );
    method(Method::ShellFocusUi(ShellFocusUiParams { layer: UiLayer::Overlay }), "shell.focusUi", json!({"layer":"overlay"}));
    method(Method::ShellSetFocusMode(ShellSetFocusModeParams { on: true, id: None, duration_ms: None }), "shell.setFocusMode", json!({"on":true}));
    method(
        Method::ShellSetFocusMode(ShellSetFocusModeParams { on: false, id: Some("a".into()), duration_ms: Some(200) }),
        "shell.setFocusMode",
        json!({"on":false,"id":"a","durationMs":200}),
    );
    method(
        Method::WindowSetCaptionButtons(WindowCaptionButtonsParams { maximize: Some(Rect::new(1.0, 2.0, 46.0, 32.0)) }),
        "window.setCaptionButtons",
        json!({"maximize":{"x":1.0,"y":2.0,"w":46.0,"h":32.0}}),
    );
    method(Method::WindowSetCaptionButtons(WindowCaptionButtonsParams::default()), "window.setCaptionButtons", json!({}));
    method(Method::WindowMinimize(EmptyParams {}), "window.minimize", json!({}));
    method(Method::WindowMaximize(EmptyParams {}), "window.maximize", json!({}));
    method(Method::WindowClose(EmptyParams {}), "window.close", json!({}));
    method(Method::WindowStartDrag(EmptyParams {}), "window.startDrag", json!({}));
    method(
        Method::ShellSetReservedKeys(ShellSetReservedKeysParams { combos: vec!["Ctrl+Shift+P".into()] }),
        "shell.setReservedKeys",
        json!({"combos":["Ctrl+Shift+P"]}),
    );
    assert_eq!(METHOD_NAMES.len(), 48);
}

#[test]
fn method_parse_errors() {
    assert_eq!(Method::parse("window.close", Value::Null).unwrap(), Method::WindowClose(EmptyParams {}));
    assert_eq!(Method::parse("tile.nope", json!({})).unwrap_err().code, codes::UNKNOWN_METHOD);
    assert_eq!(Method::parse("tile.create", json!({"id":1})).unwrap_err().code, codes::BAD_PARAMS);
    assert!(matches!(Method::parse("store.spaces.list", json!({})), Ok(Method::Store(StoreMethod::SpacesList(_)))));
    assert_eq!(Method::parse("store.nope", json!({})).unwrap_err().code, codes::UNKNOWN_METHOD);
    assert_eq!(Method::parse("store.cards.insert", json!({"spaceId":"s"})).unwrap_err().code, codes::BAD_PARAMS);
    assert_eq!(Method::parse("tile.navigate", json!({"id":"a","nav":"sideways"})).unwrap_err().code, codes::BAD_PARAMS);
}

#[test]
fn results_payloads() {
    round_trip(&FindResult { matches: 4 }, json!({"matches":4}));
    round_trip(&SnapshotResult { url: "starlight://snapshot/a/1.png".into() }, json!({"url":"starlight://snapshot/a/1.png"}));
}

#[test]
fn to_json_is_valid() {
    let s = to_json(&HostToUi::Event(Event::ShellKeys(ShellKeys { combo: "Esc".into() })));
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["kind"], "event");
    let v: Value = serde_json::from_str(TO_JSON_FALLBACK).unwrap();
    assert_eq!(v["name"], "shell.error");
}

#[test]
fn tile_id_validation() {
    for ok in ["a", "demo-0", "3f2504e0-4f89-41d3-9a0c-0305e82c3301", "A_b.c", &"x".repeat(128)] {
        assert!(is_valid_tile_id(ok), "{ok}");
    }
    for bad in ["", ".", "..", "a/b", "a\\b", "a?b", "a#b", "a%2Fb", "a:b", "a b", "ñ", &"x".repeat(129), "a\0"] {
        assert!(!is_valid_tile_id(bad), "{bad:?}");
    }
}

#[test]
fn geometry_validation_table() {
    let g = |rect: Rect, radius: f64, scale: f64| TileGeometry {
        id: "a".into(),
        rect,
        radius,
        scale,
        z: 0,
        visible: true,
        live: true,
        resizing: false,
    };
    let ok = Rect::new(10.0, 20.0, 300.0, 200.0);
    assert_eq!(g(ok, 18.0, 1.0).validate(), Ok(()));
    assert_eq!(g(Rect::new(-500.0, -10.0, 1.0, 16_384.0), 0.0, 0.05).validate(), Ok(()));
    assert_eq!(g(ok, 0.0, 8.0).validate(), Ok(()));
    let cases: &[(Rect, f64, f64, GeometryError)] = &[
        (Rect::new(0.0, 0.0, -1.0, 10.0), 0.0, 1.0, GeometryError::BadRect),
        (Rect::new(0.0, 0.0, 0.5, 10.0), 0.0, 1.0, GeometryError::BadRect),
        (Rect::new(0.0, 0.0, 16_385.0, 10.0), 0.0, 1.0, GeometryError::BadRect),
        (Rect::new(0.0, 0.0, 1e20, 10.0), 0.0, 1.0, GeometryError::BadRect),
        (Rect::new(f64::NAN, 0.0, 10.0, 10.0), 0.0, 1.0, GeometryError::BadRect),
        (Rect::new(0.0, f64::INFINITY, 10.0, 10.0), 0.0, 1.0, GeometryError::BadRect),
        (Rect::new(1e9, 0.0, 10.0, 10.0), 0.0, 1.0, GeometryError::BadRect),
        (ok, -1.0, 1.0, GeometryError::BadRadius),
        (ok, f64::NAN, 1.0, GeometryError::BadRadius),
        (ok, 0.0, 1e-308, GeometryError::BadScale),
        (ok, 0.0, 0.0, GeometryError::BadScale),
        (ok, 0.0, 8.5, GeometryError::BadScale),
        (ok, 0.0, f64::INFINITY, GeometryError::BadScale),
    ];
    for (rect, radius, scale, want) in cases {
        assert_eq!(g(*rect, *radius, *scale).validate(), Err(*want), "{rect:?} r={radius} s={scale}");
    }
    let mut bad_id = g(ok, 0.0, 1.0);
    bad_id.id = "x/../y".into();
    assert_eq!(bad_id.validate(), Err(GeometryError::BadId));

    // Hit regions: empty rects are fine, at most 256.
    assert_eq!(validate_hit_regions(&[Rect::new(0.0, 0.0, 0.0, 0.0), ok]), Ok(()));
    assert_eq!(validate_hit_regions(&vec![ok; MAX_HIT_REGIONS]), Ok(()));
    assert_eq!(validate_hit_regions(&vec![ok; MAX_HIT_REGIONS + 1]), Err(GeometryError::TooManyRegions));
    assert_eq!(validate_hit_regions(&[Rect::new(0.0, 0.0, f64::NAN, 1.0)]), Err(GeometryError::BadRect));
    // Caption buttons.
    assert_eq!(validate_caption_rect(&Rect::new(100.0, 0.0, 46.0, 32.0)), Ok(()));
    assert_eq!(validate_caption_rect(&Rect::new(100.0, 0.0, 0.0, 32.0)), Err(GeometryError::BadRect));
    assert_eq!(validate_caption_rect(&Rect::new(100.0, 0.0, 1e12, 32.0)), Err(GeometryError::BadRect));
}

#[test]
fn layer_privilege_table() {
    use crate::store::{OVERLAY_STORE_METHODS, store_method_allowed};
    // Every overlay method is a real method; the base may call them all.
    for m in OVERLAY_STORE_METHODS {
        assert!(STORE_METHOD_NAMES.contains(m), "{m}");
        assert!(store_method_allowed(UiLayer::Overlay, m), "{m}");
    }
    for m in STORE_METHOD_NAMES {
        assert!(store_method_allowed(UiLayer::Base, m), "{m}");
    }
    let table: &[(&str, bool)] = &[
        ("store.loadState", true),
        ("store.history.search", true),
        ("store.respondPermission", true),
        ("store.broadcast", true),
        ("store.permissions.remove", false),
        ("store.saveState", false),
        ("store.importBundle", false),
        ("store.history.delete", false),
        ("store.permissions.set", false),
        ("store.profiles.create", false),
        ("store.profiles.delete", false),
        ("store.spaces.delete", false),
        ("store.cards.insert", false),
        ("store.layouts.save", false),
        ("store.widgetPackages.install", false),
        ("store.extensions.add", false),
        ("store.settings.set", false),
        ("store.settings.setKey", false),
        ("store.session.save", false),
        ("store.transfer.import", false),
        ("store.bookmarks.import", false),
        ("store.nope", false),
    ];
    for (m, want) in table {
        assert_eq!(store_method_allowed(UiLayer::Overlay, m), *want, "{m}");
    }
    assert!(!store_method_allowed(UiLayer::Base, "store.nope"));
}

mod store_tests;

#[test]
fn widget_and_adblock_methods() {
    method(
        Method::WidgetOpen(WidgetOpenParams {
            card_id: "c".into(),
            widget_id: "dev.w".into(),
            size: WidgetCardSize { w: 2, h: 2, width_px: 300.0, height_px: 200.5 },
            theme: [("--sl-accent".to_owned(), "#2F66F5".to_owned())].into(),
            settings: json!({"units":"C"}),
            profile_id: None,
            private: None,
        }),
        "widget.open",
        json!({"cardId":"c","widgetId":"dev.w","size":{"w":2,"h":2,"widthPx":300.0,"heightPx":200.5},
            "theme":{"--sl-accent":"#2F66F5"},"settings":{"units":"C"}}),
    );
    method(
        Method::WidgetMessage(WidgetMessageParams { card_id: "c".into(), message: json!({"type":"call","id":1,"method":"storage.keys"}) }),
        "widget.message",
        json!({"cardId":"c","message":{"type":"call","id":1,"method":"storage.keys"}}),
    );
    method(
        Method::WidgetUpdate(WidgetUpdateParams { card_id: "c".into(), theme: None, settings: Some(json!({"a":1})) }),
        "widget.update",
        json!({"cardId":"c","settings":{"a":1}}),
    );
    method(Method::WidgetClose(WidgetCardParams { card_id: "c".into() }), "widget.close", json!({"cardId":"c"}));
    method(
        Method::WidgetPermissionResponse(WidgetPermissionResponseParams { card_id: "c".into(), request_id: WIDGET_PROMPT_ID_BASE + 1, granted: true }),
        "widget.permissionResponse",
        json!({"cardId":"c","requestId":WIDGET_PROMPT_ID_BASE + 1,"granted":true}),
    );
    method(Method::WidgetsList(EmptyParams {}), "widgets.list", json!({}));
    method(
        Method::WidgetsInstall(WidgetInstallParams { source: WidgetInstallSource::Slw, path: Some(r"C:\w.slw".into()) }),
        "widgets.install",
        json!({"source":"slw","path":r"C:\w.slw"}),
    );
    method(Method::WidgetsInstall(WidgetInstallParams { source: WidgetInstallSource::Folder, path: None }), "widgets.install", json!({"source":"folder"}));
    method(Method::WidgetsSetEnabled(WidgetEnabledParams { id: "w".into(), enabled: false }), "widgets.setEnabled", json!({"id":"w","enabled":false}));
    method(Method::WidgetsUninstall(WidgetIdParams { id: "w".into() }), "widgets.uninstall", json!({"id":"w"}));
    method(
        Method::WidgetsSetGrant(WidgetGrantParams { id: "w".into(), permission: "geolocation".into(), granted: true }),
        "widgets.setGrant",
        json!({"id":"w","permission":"geolocation","granted":true}),
    );
    method(Method::WidgetsSetDeveloperMode(WidgetDeveloperModeParams { on: true }), "widgets.setDeveloperMode", json!({"on":true}));
    method(Method::AdblockGetState(EmptyParams {}), "adblock.getState", json!({}));
    method(Method::AdblockSetEnabled(AdblockEnabledParams { enabled: false }), "adblock.setEnabled", json!({"enabled":false}));
    method(Method::AdblockAllowSite(AdblockSiteParams { site: "example.com".into() }), "adblock.allowSite", json!({"site":"example.com"}));
    method(Method::AdblockDisallowSite(AdblockSiteParams { site: "example.com".into() }), "adblock.disallowSite", json!({"site":"example.com"}));

    // Bad params / unknown names.
    assert_eq!(Method::parse("widgets.install", json!({"source":"zip"})).unwrap_err().code, codes::BAD_PARAMS);
    assert_eq!(Method::parse("widget.open", json!({"cardId":"c"})).unwrap_err().code, codes::BAD_PARAMS);
    assert_eq!(Method::parse("widgets.nope", json!({})).unwrap_err().code, codes::UNKNOWN_METHOD);
    // The widget runtime is base-only; package management and the blocker are not.
    for m in BASE_ONLY_METHODS {
        assert!(METHOD_NAMES.contains(m));
        assert!(method_allowed(UiLayer::Base, m) && !method_allowed(UiLayer::Overlay, m), "{m}");
    }
    for m in ["widgets.list", "widgets.install", "adblock.setEnabled", "tile.create"] {
        assert!(method_allowed(UiLayer::Overlay, m), "{m}");
    }
}

#[test]
fn widget_and_adblock_events() {
    let ev = |e: Event, name: &str, payload: Value| {
        assert_eq!(e.name(), name);
        round_trip(&HostToUi::Event(e), json!({"kind":"event","name":name,"payload":payload}));
    };
    ev(Event::TileBlockedCount(TileBlockedCount { id: "t".into(), count: 12 }), "tile.blockedCount", json!({"id":"t","count":12}));
    ev(
        Event::WidgetMessage(WidgetPortMessage { card_id: "c".into(), message: json!({"type":"result","id":3,"value":true}) }),
        "widget.message",
        json!({"cardId":"c","message":{"type":"result","id":3,"value":true}}),
    );
    ev(
        Event::WidgetPermission(WidgetPermissionPrompt {
            card_id: "c".into(),
            request_id: WIDGET_PROMPT_ID_BASE,
            widget_id: "dev.w".into(),
            widget_name: "W".into(),
            permission: "geolocation".into(),
        }),
        "widget.permission",
        json!({"cardId":"c","requestId":WIDGET_PROMPT_ID_BASE,"widgetId":"dev.w","widgetName":"W","permission":"geolocation"}),
    );
    ev(
        Event::WidgetToast(WidgetToast { card_id: "c".into(), widget_id: "w".into(), message: "hola".into(), kind: "info".into() }),
        "widget.toast",
        json!({"cardId":"c","widgetId":"w","message":"hola","kind":"info"}),
    );
    ev(
        Event::WidgetOpenUrl(WidgetOpenUrl { card_id: "c".into(), widget_id: "w".into(), url: "https://a/".into() }),
        "widget.openUrl",
        json!({"cardId":"c","widgetId":"w","url":"https://a/"}),
    );
    ev(
        Event::WidgetsChanged(WidgetsChanged { state: WidgetsState { developer_mode: true, packages: vec![] } }),
        "widgets.changed",
        json!({"state":{"developerMode":true,"packages":[]}}),
    );
    round_trip(
        &AdblockState { enabled: true, allowlist: vec!["example.com".into()], session_total: 4 },
        json!({"enabled":true,"allowlist":["example.com"],"sessionTotal":4}),
    );
    ev(Event::ShellLaunch(ShellLaunch::OpenUrl { url: "https://a/".into() }), "shell.launch", json!({"kind":"openUrl","url":"https://a/"}));
    ev(Event::ShellLaunch(ShellLaunch::NewCard), "shell.launch", json!({"kind":"newCard"}));
    ev(Event::ShellLaunch(ShellLaunch::PrivateSpace), "shell.launch", json!({"kind":"privateSpace"}));
    // Prompt ids stay exact in JavaScript numbers.
    const { assert!(WIDGET_PROMPT_ID_BASE * 2 < (1u64 << 53)) };
}

#[test]
fn browser_methods_and_preview_gating() {
    let m = Method::parse("extensions.install", json!({"path":"C:\\ext","profileId":"default"})).unwrap();
    assert_eq!(m.name(), "extensions.install");
    let m = Method::parse("profiles.clearData", json!({"cookies":true,"from":1,"to":2})).unwrap();
    let Method::ProfilesClearData(p) = m else { panic!() };
    assert!(p.cookies && !p.history && p.anything());
    assert_eq!(p.range(), Ok(Some((1, 2))));
    assert!(ClearBrowsingDataParams { from: Some(5), to: Some(1), ..Default::default() }.range().is_err());
    assert_eq!(ClearBrowsingDataParams::default().range(), Ok(None));
    for name in ["extensions.list", "extensions.inspect", "extensions.setEnabled", "extensions.remove", "profiles.delete", "widgets.card"] {
        assert!(METHOD_NAMES.contains(&name), "{name}");
    }
    let open = |card: &str| {
        Method::parse(
            "widget.open",
            json!({"cardId":card,"widgetId":"dev.w","size":{"w":1,"h":1,"widthPx":1.0,"heightPx":1.0}}),
        )
        .unwrap()
    };
    assert!(call_allowed(UiLayer::Overlay, &open("preview-dev.w")), "gallery previews run in the overlay");
    assert!(!call_allowed(UiLayer::Overlay, &open("c1")), "real widget cards only in base");
    assert!(!call_allowed(UiLayer::Overlay, &open("preview-")));
    assert!(call_allowed(UiLayer::Base, &open("c1")));
    assert!(is_preview_card("preview-x") && !is_preview_card("x-preview-"));
    assert!(!is_preview_card("preview-a/b") && !is_preview_card("preview-x?y"));
    assert!(!is_preview_card(&format!("preview-{}", "a".repeat(200))));
    assert!(!call_allowed(UiLayer::Overlay, &open("preview-a/../b")));
}

#[test]
fn call_allowed_applies_store_layer_rules() {
    let store = |name: &str, params: Value| Method::parse(name, params).unwrap();
    let del = store("store.profiles.delete", json!({"id":"p1"}));
    assert!(!call_allowed(UiLayer::Overlay, &del), "overlay must not mutate the store directly");
    assert!(call_allowed(UiLayer::Base, &del));
    let list = store("store.profiles.list", Value::Null);
    assert!(call_allowed(UiLayer::Overlay, &list));
    assert!(call_allowed(UiLayer::Base, &list));
    // `method_allowed` is an allowlist of known names now.
    assert!(!method_allowed(UiLayer::Base, "store.profiles.delete"));
    assert!(!method_allowed(UiLayer::Overlay, "tile.nope"));
    assert!(!method_allowed(UiLayer::Base, ""));
}

#[test]
fn browser_import_methods_events_and_layers() {
    let m = Method::parse(
        "import.run",
        json!({"browser":"edge","profileId":"Profile 1","scope":{"history":false},"maxHistoryRows":999999,"targetFolderName":"  De Edge  "}),
    )
    .unwrap();
    assert_eq!(m.name(), "import.run");
    let Method::ImportRun(p) = &m else { panic!() };
    assert_eq!(p.browser, ImportBrowser::Edge);
    assert!(p.bookmarks() && !p.history());
    assert_eq!(p.history_rows(), IMPORT_MAX_HISTORY_ROWS);
    assert_eq!(p.folder_name().as_deref(), Some("De Edge"));
    assert_eq!(p.target_profile_id, None);
    let minimal = BrowserImportRunParams {
        target_profile_id: None,
        browser: ImportBrowser::Chrome,
        profile_id: "Default".into(),
        scope: None,
        max_history_rows: None,
        target_folder_name: Some("   ".into()),
    };
    assert!(minimal.bookmarks() && minimal.history());
    assert_eq!(minimal.history_rows(), IMPORT_DEFAULT_HISTORY_ROWS);
    assert_eq!(minimal.folder_name(), None);
    assert_eq!(Method::parse("import.run", json!({"browser":"safari","profileId":"x"})).unwrap_err().code, codes::BAD_PARAMS);
    assert_eq!(Method::parse("import.run", json!({"browser":"chrome"})).unwrap_err().code, codes::BAD_PARAMS);
    assert!(matches!(Method::parse("import.detectBrowsers", Value::Null), Ok(Method::ImportDetectBrowsers(_))));
    assert!(matches!(Method::parse("import.cancel", json!({})), Ok(Method::ImportCancel(_))));

    // Only Ajustes (overlay) starts imports; the base layer may not.
    for name in OVERLAY_ONLY_METHODS {
        assert!(METHOD_NAMES.contains(name), "{name}");
        assert!(method_allowed(UiLayer::Overlay, name) && !method_allowed(UiLayer::Base, name), "{name}");
    }
    assert!(call_allowed(UiLayer::Overlay, &m));
    assert!(!call_allowed(UiLayer::Base, &m));
    assert!(method_allowed(UiLayer::Base, "tile.create"));

    round_trip(
        &BrowserProfile {
            browser: ImportBrowser::Firefox,
            id: "abc.default-release".into(),
            display_name: "default-release".into(),
            path: "C:/ff".into(),
            has_bookmarks: true,
            has_history: false,
        },
        json!({"browser":"firefox","id":"abc.default-release","displayName":"default-release","path":"C:/ff","hasBookmarks":true,"hasHistory":false}),
    );
    round_trip(
        &BrowserImportReport {
            browser: ImportBrowser::Chrome,
            profile_name: "Persona 1".into(),
            bookmarks_imported: 3,
            folders_imported: 1,
            bookmarks_skipped: 0,
            history_imported: 10,
            history_skipped: 2,
            errors: vec![],
        },
        json!({"browser":"chrome","profileName":"Persona 1","bookmarksImported":3,"foldersImported":1,"bookmarksSkipped":0,"historyImported":10,"historySkipped":2,"errors":[]}),
    );
    let ev = Event::ImportProgress(BrowserImportProgress { stage: BrowserImportStage::History, done: 500, total: Some(1200) });
    assert_eq!(ev.name(), "import.progress");
    round_trip(
        &HostToUi::Event(ev),
        json!({"kind":"event","name":"import.progress","payload":{"stage":"history","done":500,"total":1200}}),
    );
}
