use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use sl_widgets::broker::OutboundEvent;
use sl_widgets::rpc::*;
use sl_widgets::*;

#[derive(Clone, Default)]
struct TestClock(Arc<AtomicU64>);
impl Clock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}
impl TestClock {
    fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct MockHost {
    storage: HashMap<String, BTreeMap<String, Value>>,
    dns: HashMap<String, Vec<IpAddr>>,
    /// url → response
    routes: HashMap<String, HopResponse>,
    sent: Vec<HopRequest>,
    opened: Vec<String>,
    toasts: Vec<String>,
    clock: Option<TestClock>,
    /// ms the transport "takes"
    latency: u64,
}

impl NetIo for MockHost {
    fn resolve(&mut self, host: &str, _port: u16) -> std::io::Result<Vec<IpAddr>> {
        Ok(self.dns.get(host).cloned().unwrap_or_else(|| vec!["93.184.216.34".parse().unwrap()]))
    }
    fn send(&mut self, req: &HopRequest) -> Result<HopResponse, RpcError> {
        self.sent.push(req.clone());
        if let Some(c) = &self.clock {
            c.advance(self.latency);
        }
        Ok(self.routes.get(&req.url).cloned().unwrap_or(HopResponse {
            status: 200,
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("Set-Cookie".into(), "sid=1".into()),
            ],
            body: br#"{"ok":true}"#.to_vec(),
            truncated: false,
        }))
    }
}

impl HostServices for MockHost {
    fn storage_get(&mut self, i: &str, k: &str) -> Result<Option<Value>, RpcError> {
        Ok(self.storage.get(i).and_then(|m| m.get(k)).cloned())
    }
    fn storage_set(&mut self, i: &str, k: &str, v: &Value) -> Result<(), RpcError> {
        self.storage.entry(i.into()).or_default().insert(k.into(), v.clone());
        Ok(())
    }
    fn storage_delete(&mut self, i: &str, k: &str) -> Result<(), RpcError> {
        self.storage.entry(i.into()).or_default().remove(k);
        Ok(())
    }
    fn storage_all(&mut self, i: &str) -> Result<BTreeMap<String, Value>, RpcError> {
        Ok(self.storage.get(i).cloned().unwrap_or_default())
    }
    fn settings(&mut self, _i: &str) -> Result<Value, RpcError> {
        Ok(json!({"units":"C"}))
    }
    fn theme_tokens(&mut self) -> Result<BTreeMap<String, String>, RpcError> {
        Ok(BTreeMap::from([("accent".into(), "#2f66f5".into())]))
    }
    fn open_url(&mut self, _w: &str, url: &str) -> Result<(), RpcError> {
        self.opened.push(url.into());
        Ok(())
    }
    fn toast(&mut self, _w: &str, m: &str, _k: ToastKind) -> Result<(), RpcError> {
        self.toasts.push(m.into());
        Ok(())
    }
    fn history_search(&mut self, _q: &str, limit: u32) -> Result<Vec<HistoryItem>, RpcError> {
        Ok(vec![HistoryItem { url: "https://a.b".into(), title: "A".into(), visited_at: f64::from(limit) }])
    }
    fn system_metrics(&mut self) -> Result<SystemMetrics, RpcError> {
        Ok(SystemMetrics { cpu_percent: 41.5, ram_used_gb: 9.2, ram_total_gb: 16.0, ram_percent: 57.5, cores: 8 })
    }
}

const INST: &str = "card-1";

fn broker_with(perms: Value) -> (Broker, MockHost, TestClock) {
    let clock = TestClock::default();
    clock.advance(1_000_000);
    let mut b = Broker::with_clock(BrokerLimits::default(), Box::new(clock.clone()));
    b.register_widget(&json!({"id":"com.test.w","name":"T","version":"1","apiVersion":1,"entry":"i.js","permissions":perms}))
        .unwrap();
    let size = WidgetSize { w: 2, h: 2, width_px: 300.0, height_px: 300.0 };
    let ready = b.open_instance("com.test.w", INST, size, BTreeMap::new(), json!({})).unwrap();
    assert!(matches!(ready, HostMessage::Ready(_)));
    let host = MockHost { clock: Some(clock.clone()), ..Default::default() };
    (b, host, clock)
}

fn call(b: &mut Broker, h: &mut MockHost, method: &str, params: Value) -> Result<Value, RpcError> {
    let raw = json!({"type":"call","id":1,"method":method,"params":params}).to_string();
    match b.handle_message(INST, &raw, h) {
        Reply::Send(HostMessage::Result { value, error, .. }) => match error {
            Some(e) => Err(e),
            None => Ok(value.unwrap_or(Value::Null)),
        },
        other => panic!("unexpected reply {other:?}"),
    }
}

fn code(r: Result<Value, RpcError>) -> ErrorCode {
    r.expect_err("expected an error").code
}

fn all() -> Value {
    json!(["storage", "network:api.example.com", "network:*.feeds.org", "network:opt.example.com?", "history", "geolocation?"])
}

#[test]
fn storage_and_quota() {
    let (mut b, mut h, _) = broker_with(all());
    call(&mut b, &mut h, "storage.set", json!({"key":"a","value":{"n":1}})).unwrap();
    assert_eq!(call(&mut b, &mut h, "storage.get", json!({"key":"a"})).unwrap(), json!({"n":1}));
    assert_eq!(call(&mut b, &mut h, "storage.get", json!({"key":"zz"})).unwrap(), Value::Null);
    assert_eq!(call(&mut b, &mut h, "storage.keys", json!({})).unwrap(), json!(["a"]));
    assert_eq!(code(call(&mut b, &mut h, "storage.get", json!({"key":""}))), ErrorCode::BadParams);
    assert_eq!(code(call(&mut b, &mut h, "storage.get", json!({"key":"a","extra":1}))), ErrorCode::BadParams);
    // Value over 256 KiB.
    let big = "x".repeat(300 * 1024);
    assert_eq!(code(call(&mut b, &mut h, "storage.set", json!({"key":"b","value":big}))), ErrorCode::QuotaExceeded);
    // Fill to the 1 MiB quota with 200 KiB values.
    let chunk = "y".repeat(200 * 1024);
    for i in 0..5 {
        call(&mut b, &mut h, "storage.set", json!({"key":format!("k{i}"),"value":chunk})).unwrap();
    }
    assert_eq!(code(call(&mut b, &mut h, "storage.set", json!({"key":"k5","value":chunk}))), ErrorCode::QuotaExceeded);
    // Overwriting an existing key accounts for the freed space.
    call(&mut b, &mut h, "storage.set", json!({"key":"k4","value":chunk})).unwrap();
    // Storage is per instance: a second instance has its own quota.
    let size = WidgetSize { w: 1, h: 1, width_px: 1.0, height_px: 1.0 };
    b.open_instance("com.test.w", "card-2", size, BTreeMap::new(), json!({})).unwrap();
    let r = b.handle_call("card-2", 9, "storage.set", Some(json!({"key":"k","value":chunk})), &mut h);
    assert!(matches!(r, Reply::Send(HostMessage::Result { error: None, .. })));
    assert!(h.storage["card-2"].contains_key("k") && !h.storage[INST].contains_key("k"));
}

#[test]
fn storage_watch_emits_events() {
    let (mut b, mut h, _) = broker_with(all());
    let w = call(&mut b, &mut h, "storage.watch", json!({"keys":["a"]})).unwrap();
    let watch_id = w["watchId"].as_u64().unwrap() as u32;
    call(&mut b, &mut h, "storage.set", json!({"key":"a","value":1})).unwrap();
    call(&mut b, &mut h, "storage.set", json!({"key":"other","value":1})).unwrap();
    let ev = b.take_events();
    assert_eq!(ev.len(), 1);
    assert_eq!(
        ev[0],
        OutboundEvent {
            instance_id: INST.into(),
            message: HostMessage::Event(WidgetEvent::Storage(StorageChange { watch_id, key: "a".into(), value: json!(1) }))
        }
    );
    call(&mut b, &mut h, "storage.unwatch", json!({"watchId":watch_id})).unwrap();
    call(&mut b, &mut h, "storage.set", json!({"key":"a","value":2})).unwrap();
    assert!(b.take_events().is_empty());
}

#[test]
fn missing_permission_is_denied() {
    let (mut b, mut h, _) = broker_with(json!([]));
    let e = call(&mut b, &mut h, "storage.get", json!({"key":"a"})).unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionDenied);
    assert_eq!(e.permission.as_deref(), Some("storage"));
    assert_eq!(code(call(&mut b, &mut h, "browser.history.search", json!({}))), ErrorCode::PermissionDenied);
    assert_eq!(code(call(&mut b, &mut h, "browser.downloads.list", json!({}))), ErrorCode::PermissionDenied);
    assert_eq!(code(call(&mut b, &mut h, "browser.audio.list", json!({}))), ErrorCode::PermissionDenied);
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/"}))), ErrorCode::PermissionDenied);
    assert_eq!(code(call(&mut b, &mut h, "geo.current", json!({}))), ErrorCode::PermissionDenied);
    assert_eq!(code(call(&mut b, &mut h, "fs.read", json!({}))), ErrorCode::UnknownMethod);
    assert_eq!(code(call(&mut b, &mut h, "storage.nuke", json!({}))), ErrorCode::UnknownMethod);
    // Permission-free calls work.
    assert_eq!(call(&mut b, &mut h, "settings.get", json!({})).unwrap(), json!({"units":"C"}));
    assert_eq!(call(&mut b, &mut h, "theme.tokens", Value::Null).unwrap(), json!({"accent":"#2f66f5"}));
    // With the permission, history works and the limit is clamped.
    let (mut b, mut h, _) = broker_with(all());
    let r = call(&mut b, &mut h, "browser.history.search", json!({"limit": 5000})).unwrap();
    assert_eq!(r[0]["visitedAt"], json!(100.0));
}

#[test]
fn optional_permission_needs_grant() {
    let (mut b, mut h, _) = broker_with(all());
    let e = call(&mut b, &mut h, "geo.current", json!({})).unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionRequired);
    assert_eq!(e.permission.as_deref(), Some("geolocation"));
    let e = call(&mut b, &mut h, "net.fetch", json!({"url":"https://opt.example.com/x"})).unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionRequired);
    assert_eq!(e.permission.as_deref(), Some("network:opt.example.com"));
    assert!(h.sent.is_empty());

    // permissions.request → prompt → user grants → granted.
    let raw = json!({"type":"call","id":42,"method":"permissions.request","params":{"permission":"geolocation"}}).to_string();
    let Reply::Prompt { request_id, permission, widget_id } = b.handle_message(INST, &raw, &mut h) else { panic!() };
    assert_eq!((permission.as_str(), widget_id.as_str()), ("geolocation", "com.test.w"));
    let msg = b.resolve_prompt(INST, request_id, true).unwrap();
    assert_eq!(msg, HostMessage::ok(42, json!({"granted": true})));
    assert_eq!(b.grants("com.test.w"), vec!["geolocation".to_owned()]);
    assert!(matches!(b.take_events()[0].message, HostMessage::Event(WidgetEvent::Permissions(_))));
    // Granted now; the mock host does not implement geolocation.
    assert_eq!(code(call(&mut b, &mut h, "geo.current", json!({}))), ErrorCode::Unsupported);
    // Denied prompt leaves it ungranted; required/undeclared cannot be granted.
    b.set_grant("com.test.w", "geolocation", false).unwrap();
    let Reply::Prompt { request_id, .. } = b.handle_message(INST, &raw, &mut h) else { panic!() };
    assert_eq!(b.resolve_prompt(INST, request_id, false).unwrap(), HostMessage::ok(42, json!({"granted": false})));
    assert_eq!(code(call(&mut b, &mut h, "geo.current", json!({}))), ErrorCode::PermissionRequired);
    assert!(b.set_grant("com.test.w", "storage", true).is_err());
    assert!(b.set_grant("com.test.w", "downloads", true).is_err());
    assert_eq!(code(call(&mut b, &mut h, "permissions.request", json!({"permission":"downloads"}))), ErrorCode::PermissionDenied);
    // Network optional grant.
    b.set_grant("com.test.w", "network:opt.example.com", true).unwrap();
    call(&mut b, &mut h, "net.fetch", json!({"url":"https://opt.example.com/x"})).unwrap();
    // Re-registering keeps still-optional grants.
    b.register_widget(&json!({"id":"com.test.w","name":"T","version":"2","apiVersion":1,"entry":"i.js","permissions":["network:opt.example.com?"]}))
        .unwrap();
    assert_eq!(b.grants("com.test.w"), vec!["network:opt.example.com".to_owned()]);
}

#[test]
fn fetch_policy() {
    let (mut b, mut h, _) = broker_with(all());
    // OK: declared host, cookies stripped both ways, credentials headers dropped.
    let r = call(
        &mut b,
        &mut h,
        "net.fetch",
        json!({"url":"https://api.example.com/v1?q=1#frag","headers":[["Cookie","a=b"],["Authorization","x"],["Accept","application/json"]]}),
    )
    .unwrap();
    assert_eq!(r["status"], 200);
    assert_eq!(r["body"], r#"{"ok":true}"#);
    assert_eq!(r["bodyEncoding"], "text");
    assert!(r["headers"].as_array().unwrap().iter().all(|h| h[0] != "set-cookie"));
    let sent = h.sent.last().unwrap();
    assert_eq!(sent.url, "https://api.example.com/v1?q=1");
    assert_eq!(sent.headers, vec![("accept".to_owned(), "application/json".to_owned())]);
    assert_eq!(sent.pinned[0].to_string(), "93.184.216.34:443");
    // Wildcard subdomain.
    call(&mut b, &mut h, "net.fetch", json!({"url":"https://a.feeds.org/rss"})).unwrap();

    let deny = |b: &mut Broker, h: &mut MockHost, url: &str| code(call(b, h, "net.fetch", json!({ "url": url })));
    // Undeclared host / apex of wildcard / lookalike.
    assert_eq!(deny(&mut b, &mut h, "https://evil.com/"), ErrorCode::PermissionDenied);
    assert_eq!(deny(&mut b, &mut h, "https://feeds.org/"), ErrorCode::PermissionDenied);
    assert_eq!(deny(&mut b, &mut h, "https://api.example.com.evil.com/"), ErrorCode::PermissionDenied);
    assert_eq!(deny(&mut b, &mut h, "https://api.example.com:8443/"), ErrorCode::PermissionDenied);
    // http and other schemes.
    assert_eq!(deny(&mut b, &mut h, "http://api.example.com/"), ErrorCode::NetworkBlocked);
    assert_eq!(deny(&mut b, &mut h, "file:///C:/Windows/win.ini"), ErrorCode::NetworkBlocked);
    assert_eq!(deny(&mut b, &mut h, "https://user:pw@api.example.com/"), ErrorCode::NetworkBlocked);
    // IP literals.
    assert_eq!(deny(&mut b, &mut h, "https://127.0.0.1/"), ErrorCode::NetworkBlocked);
    assert_eq!(deny(&mut b, &mut h, "https://[::1]/"), ErrorCode::NetworkBlocked);
    assert_eq!(deny(&mut b, &mut h, "https://0x7f000001/"), ErrorCode::NetworkBlocked);
    let n = h.sent.len();
    // Private IP after DNS (rebinding / internal names).
    h.dns.insert("api.example.com".into(), vec!["8.8.8.8".parse().unwrap(), "192.168.1.10".parse().unwrap()]);
    assert_eq!(deny(&mut b, &mut h, "https://api.example.com/"), ErrorCode::NetworkBlocked);
    h.dns.insert("api.example.com".into(), vec!["::ffff:127.0.0.1".parse().unwrap()]);
    assert_eq!(deny(&mut b, &mut h, "https://api.example.com/"), ErrorCode::NetworkBlocked);
    h.dns.insert("api.example.com".into(), vec!["169.254.169.254".parse().unwrap()]);
    assert_eq!(deny(&mut b, &mut h, "https://api.example.com/"), ErrorCode::NetworkBlocked);
    assert_eq!(h.sent.len(), n, "nothing was sent for blocked targets");
    h.dns.clear();
    // Body on GET, oversized body.
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/","body":"x"}))), ErrorCode::BadParams);
    let big = "x".repeat(70 * 1024);
    assert_eq!(
        code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/","method":"POST","body":big}))),
        ErrorCode::TooLarge
    );
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/","method":"DELETE"}))), ErrorCode::BadParams);
}

fn redirect(to: &str) -> HopResponse {
    HopResponse { status: 302, headers: vec![("Location".into(), to.into())], body: vec![], truncated: false }
}

#[test]
fn fetch_redirects() {
    let (mut b, mut h, _) = broker_with(all());
    // Same-host redirect is followed (relative Location).
    h.routes.insert("https://api.example.com/a".into(), redirect("/b"));
    let r = call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/a"})).unwrap();
    assert_eq!(r["url"], "https://api.example.com/b");
    assert_eq!(r["redirected"], true);
    // Off-host redirect, even to another declared host, is refused.
    h.routes.insert("https://api.example.com/c".into(), redirect("https://a.feeds.org/"));
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/c"}))), ErrorCode::NetworkBlocked);
    h.routes.insert("https://api.example.com/d".into(), redirect("https://evil.com/"));
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/d"}))), ErrorCode::NetworkBlocked);
    // Downgrade to http / private IP / other port refused.
    h.routes.insert("https://api.example.com/e".into(), redirect("http://api.example.com/e2"));
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/e"}))), ErrorCode::NetworkBlocked);
    h.routes.insert("https://api.example.com/f".into(), redirect("https://127.0.0.1/"));
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/f"}))), ErrorCode::NetworkBlocked);
    h.routes.insert("https://api.example.com/g".into(), redirect("https://api.example.com:444/"));
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/g"}))), ErrorCode::NetworkBlocked);
    // Redirect loop.
    h.routes.insert("https://api.example.com/loop".into(), redirect("/loop"));
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/loop"}))), ErrorCode::NetworkBlocked);
    // 303 after POST becomes GET without body.
    h.routes.insert("https://api.example.com/post".into(), HopResponse { status: 303, ..redirect("/done") });
    call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/post","method":"POST","body":"x"})).unwrap();
    let last = h.sent.last().unwrap();
    assert_eq!((last.method, last.body.is_none()), ("GET", true));
}

#[test]
fn fetch_size_and_time_limits() {
    let (mut b, mut h, _) = broker_with(all());
    h.routes.insert(
        "https://api.example.com/big".into(),
        HopResponse { status: 200, headers: vec![], body: vec![b'a'; 16], truncated: true },
    );
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/big"}))), ErrorCode::TooLarge);
    assert_eq!(h.sent.last().unwrap().max_response_bytes, 2 * 1024 * 1024);
    h.latency = 20_000;
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/slow"}))), ErrorCode::Timeout);
    assert!(h.sent.last().unwrap().timeout_ms <= 15_000);
    // Binary bodies are base64.
    h.latency = 0;
    h.routes.insert(
        "https://api.example.com/img".into(),
        HopResponse { status: 200, headers: vec![("content-type".into(), "image/png".into())], body: vec![0, 159, 146], truncated: false },
    );
    let r = call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/img"})).unwrap();
    assert_eq!((r["bodyEncoding"].as_str(), r["body"].as_str()), (Some("base64"), Some("AJ+S")));
}

#[test]
fn fetch_rate_limit() {
    let (mut b, mut h, clock) = broker_with(all());
    for _ in 0..30 {
        call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/"})).unwrap();
    }
    assert_eq!(code(call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/"}))), ErrorCode::RateLimited);
    clock.advance(2_000);
    call(&mut b, &mut h, "net.fetch", json!({"url":"https://api.example.com/"})).unwrap();
}

#[test]
fn open_url_and_toast() {
    let (mut b, mut h, clock) = broker_with(json!([]));
    for bad in ["javascript:alert(1)", "file:///C:/x", "data:text/html,x", "starlight://app/", "chrome://settings", "nope"] {
        let c = code(call(&mut b, &mut h, "ui.openUrl", json!({ "url": bad })));
        assert!(matches!(c, ErrorCode::PermissionDenied | ErrorCode::BadParams), "{bad}: {c:?}");
    }
    call(&mut b, &mut h, "ui.openUrl", json!({"url":"https://example.com/a"})).unwrap();
    call(&mut b, &mut h, "ui.openUrl", json!({"url":"http://example.com/b"})).unwrap();
    assert_eq!(code(call(&mut b, &mut h, "ui.openUrl", json!({"url":"https://example.com/c"}))), ErrorCode::RateLimited);
    clock.advance(5_000);
    call(&mut b, &mut h, "ui.openUrl", json!({"url":"https://example.com/c"})).unwrap();
    assert_eq!(h.opened.len(), 3);

    call(&mut b, &mut h, "ui.toast", json!({"message":"hola\u{0007}","kind":"success"})).unwrap();
    assert_eq!(h.toasts, vec!["hola".to_owned()]);
    assert_eq!(code(call(&mut b, &mut h, "ui.toast", json!({"message":""}))), ErrorCode::BadParams);
    assert_eq!(code(call(&mut b, &mut h, "ui.toast", json!({"message":"x".repeat(201)}))), ErrorCode::BadParams);
    call(&mut b, &mut h, "ui.toast", json!({"message":"2"})).unwrap();
    call(&mut b, &mut h, "ui.toast", json!({"message":"3"})).unwrap();
    assert_eq!(code(call(&mut b, &mut h, "ui.toast", json!({"message":"4"}))), ErrorCode::RateLimited);
}

#[test]
fn malformed_messages_and_closed_instances() {
    let (mut b, mut h, _) = broker_with(all());
    assert_eq!(b.handle_message(INST, "not json", &mut h), Reply::None);
    assert_eq!(b.handle_message(INST, r#"{"type":"hello","sdkVersion":"0.1.0","protocol":1}"#, &mut h), Reply::None);
    let r = b.handle_message(INST, r#"{"type":"call","id":5,"method":1}"#, &mut h);
    assert!(matches!(r, Reply::Send(HostMessage::Result { id: 5, error: Some(RpcError { code: ErrorCode::BadParams, .. }), .. })));
    b.close_instance(INST);
    assert_eq!(code(call(&mut b, &mut h, "settings.get", json!({}))), ErrorCode::NotReady);
    // Unknown widget cannot be opened.
    let size = WidgetSize { w: 1, h: 1, width_px: 1.0, height_px: 1.0 };
    assert!(b.open_instance("com.nope", "x", size, BTreeMap::new(), json!({})).is_err());
    // Permissions query reports state.
    let (mut b, mut h, _) = broker_with(all());
    let q = call(&mut b, &mut h, "permissions.query", json!({})).unwrap();
    assert_eq!(q[5], json!({"permission":"geolocation","optional":true,"granted":false}));
}

#[test]
fn geo_rate_limit() {
    let (mut b, mut h, clock) = broker_with(all());
    b.set_grant("com.test.w", "geolocation", true).unwrap();
    // Capacity is 2; MockHost returns Unsupported after passing the rate limiter.
    assert_eq!(code(call(&mut b, &mut h, "geo.current", json!({}))), ErrorCode::Unsupported);
    assert_eq!(code(call(&mut b, &mut h, "geo.current", json!({}))), ErrorCode::Unsupported);
    assert_eq!(code(call(&mut b, &mut h, "geo.current", json!({}))), ErrorCode::RateLimited);
    clock.advance(10_000);
    assert_eq!(code(call(&mut b, &mut h, "geo.current", json!({}))), ErrorCode::Unsupported);
}

#[test]
fn system_metrics_requires_permission() {
    let (mut b, mut h, _) = broker_with(json!([]));
    let r = b.handle_message(INST, r#"{"type":"call","id":1,"method":"system.metrics","params":{}}"#, &mut h);
    match r {
        Reply::Send(HostMessage::Result { error: Some(e), .. }) => {
            assert_eq!(e.code, ErrorCode::PermissionDenied);
            assert_eq!(e.permission.as_deref(), Some("system"));
        }
        other => panic!("unexpected reply {other:?}"),
    }

    let (mut b, mut h, _) = broker_with(json!(["system"]));
    let got = call(&mut b, &mut h, "system.metrics", json!({})).unwrap();
    assert_eq!(
        got,
        json!({"cpuPercent": 41.5, "ramUsedGb": 9.2, "ramTotalGb": 16.0, "ramPercent": 57.5, "cores": 8})
    );
}
