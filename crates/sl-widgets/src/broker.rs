//! Permission broker: authorizes and executes every RPC call a widget instance sends.
//!
//! The shell owns one [`Broker`], registers installed widgets ([`Broker::register_widget`]),
//! restores persisted runtime grants ([`Broker::set_grant`]), opens an instance per widget card
//! ([`Broker::open_instance`]) bound to the `MessagePort` it transferred, and feeds each port
//! message to [`Broker::handle_message`]. The broker calls back into [`HostServices`] (storage,
//! settings, theme, history, network...) only **after** the call is authorized.
//!
//! Synchronous by design: run it on a worker thread (`net.fetch` blocks in [`NetIo::send`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub use crate::net::{Clock, SystemClock};
use crate::error::PackageError;
use crate::manifest::{HostPattern, ParsedManifest, Permission, parse_manifest};
use crate::net::{NetIo, NetLimits, fetch};
use crate::rpc::*;

/// Host capabilities used by the broker. Methods are only invoked for authorized calls with
/// validated parameters. Default implementations return `unsupported`.
pub trait HostServices: NetIo {
    // ---- per-instance storage (sl-core `WidgetState`, instance id = card id)
    fn storage_get(&mut self, instance_id: &str, key: &str) -> Result<Option<Value>, RpcError>;
    fn storage_set(&mut self, instance_id: &str, key: &str, value: &Value) -> Result<(), RpcError>;
    fn storage_delete(&mut self, instance_id: &str, key: &str) -> Result<(), RpcError>;
    fn storage_all(&mut self, instance_id: &str) -> Result<BTreeMap<String, Value>, RpcError>;
    /// Instance settings (validated against the manifest schema by the shell when saved).
    fn settings(&mut self, instance_id: &str) -> Result<Value, RpcError>;
    fn theme_tokens(&mut self) -> Result<BTreeMap<String, String>, RpcError>;
    /// Open a validated http(s) URL in a new card / the default browser.
    fn open_url(&mut self, widget_id: &str, url: &str) -> Result<(), RpcError>;
    fn toast(&mut self, widget_id: &str, message: &str, kind: ToastKind) -> Result<(), RpcError>;
    fn history_search(&mut self, _query: &str, _limit: u32) -> Result<Vec<HistoryItem>, RpcError> {
        Err(RpcError::unsupported())
    }
    fn downloads_list(&mut self, _limit: u32) -> Result<Vec<DownloadItem>, RpcError> {
        Err(RpcError::unsupported())
    }
    fn audio_list(&mut self) -> Result<Vec<AudioTile>, RpcError> {
        Err(RpcError::unsupported())
    }
    fn audio_control(&mut self, _tile_id: &str, _action: AudioAction) -> Result<(), RpcError> {
        Err(RpcError::unsupported())
    }
    fn geolocation(&mut self) -> Result<GeoPosition, RpcError> {
        Err(RpcError::unsupported())
    }
    fn system_metrics(&mut self) -> Result<SystemMetrics, RpcError> {
        Err(RpcError::unsupported())
    }
}

/// Token bucket: `capacity` calls, refilled at one per `refill_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    pub capacity: u32,
    pub refill_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerLimits {
    /// Bytes (key + JSON value) per instance.
    pub storage_quota_bytes: usize,
    pub storage_max_keys: usize,
    pub storage_max_key_len: usize,
    pub storage_max_value_bytes: usize,
    pub max_watches: usize,
    pub open_url: Rate,
    pub toast: Rate,
    pub fetch: Rate,
    pub geo: Rate,
    pub max_toast_chars: usize,
    pub max_history_limit: u32,
    pub net: NetLimits,
}

impl Default for BrokerLimits {
    fn default() -> Self {
        Self {
            storage_quota_bytes: 1024 * 1024,
            storage_max_keys: 512,
            storage_max_key_len: 256,
            storage_max_value_bytes: 256 * 1024,
            max_watches: 32,
            open_url: Rate { capacity: 2, refill_ms: 5_000 },
            toast: Rate { capacity: 3, refill_ms: 10_000 },
            fetch: Rate { capacity: 30, refill_ms: 2_000 },
            geo: Rate { capacity: 2, refill_ms: 10_000 },
            max_toast_chars: 200,
            max_history_limit: 100,
            net: NetLimits::default(),
        }
    }
}

#[derive(Debug, Clone)]
struct Bucket {
    tokens: f64,
    last_ms: u64,
}

impl Bucket {
    fn new(rate: Rate, now: u64) -> Self {
        Self { tokens: f64::from(rate.capacity), last_ms: now }
    }
    fn take(&mut self, rate: Rate, now: u64) -> bool {
        let elapsed = now.saturating_sub(self.last_ms) as f64;
        self.tokens = (self.tokens + elapsed / rate.refill_ms.max(1) as f64).min(f64::from(rate.capacity));
        self.last_ms = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

struct WidgetEntry {
    manifest: ParsedManifest,
    /// Optional permissions granted at runtime (canonical strings without `?`).
    grants: BTreeSet<String>,
}

struct Instance {
    widget_id: String,
    open_url: Bucket,
    toast: Bucket,
    fetch: Bucket,
    geo: Bucket,
    /// watch id → keys (None = all)
    watches: BTreeMap<u32, Option<BTreeSet<String>>>,
    /// Pending `permissions.request` prompts: request id → (call id, permission).
    prompts: BTreeMap<u32, (u32, String)>,
}

/// Outcome of one message.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Post this to the widget's port.
    Send(HostMessage),
    /// Ask the user (`"<widget name> wants <permission>"`), then call
    /// [`Broker::resolve_prompt`] and post what it returns.
    Prompt { request_id: u32, widget_id: String, permission: String },
    /// Nothing to send (e.g. a malformed hello).
    None,
}

/// An authorized, rate-limited `net.fetch` ready to run **off** the broker's thread
/// ([`Broker::begin_fetch`]): it owns everything the exchange needs (`Send`), so a slow server
/// never blocks other widgets' calls.
#[derive(Debug, Clone)]
pub struct FetchJob {
    /// The widget's call id (the reply is `HostMessage::ok/err(call_id, …)`).
    pub call_id: u32,
    params: FetchParams,
    active: Vec<HostPattern>,
    pending: Vec<HostPattern>,
    limits: NetLimits,
}

impl FetchJob {
    /// Performs the fetch (DNS, pinned hops, same-host redirects) and returns the message to
    /// post to the instance's port.
    pub fn run(&self, io: &mut dyn NetIo, clock: &dyn Clock) -> HostMessage {
        match fetch(&self.params, &self.active, &self.pending, &self.limits, io, clock).and_then(to_value) {
            Ok(v) => HostMessage::ok(self.call_id, v),
            Err(e) => HostMessage::err(self.call_id, e),
        }
    }
}

/// Event the host must deliver to an instance's port.
#[derive(Debug, Clone, PartialEq)]
pub struct OutboundEvent {
    pub instance_id: String,
    pub message: HostMessage,
}

pub struct Broker {
    widgets: HashMap<String, WidgetEntry>,
    instances: HashMap<String, Instance>,
    limits: BrokerLimits,
    clock: Box<dyn Clock + Send>,
    next_id: u32,
    outbox: Vec<OutboundEvent>,
}

impl Default for Broker {
    fn default() -> Self {
        Self::new(BrokerLimits::default())
    }
}

fn parse<T: DeserializeOwned>(params: Option<Value>) -> Result<T, RpcError> {
    let v = match params {
        None | Some(Value::Null) => json!({}),
        Some(v) => v,
    };
    serde_json::from_value(v).map_err(|e| RpcError::bad_params(e.to_string()))
}

fn to_value<T: serde::Serialize>(v: T) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(|e| RpcError::new(ErrorCode::Internal, e.to_string()))
}

impl Broker {
    pub fn new(limits: BrokerLimits) -> Self {
        Self::with_clock(limits, Box::new(SystemClock))
    }

    pub fn with_clock(limits: BrokerLimits, clock: Box<dyn Clock + Send>) -> Self {
        Self { widgets: HashMap::new(), instances: HashMap::new(), limits, clock, next_id: 1, outbox: Vec::new() }
    }

    pub fn limits(&self) -> &BrokerLimits {
        &self.limits
    }

    /// Registers (or updates) an installed widget. Existing grants are kept only for
    /// permissions that are still declared optional.
    pub fn register_widget(&mut self, manifest: &Value) -> Result<(), PackageError> {
        let parsed = parse_manifest(manifest)?;
        let id = parsed.id().to_owned();
        let old = self.widgets.remove(&id).map(|w| w.grants).unwrap_or_default();
        let grants =
            old.into_iter().filter(|g| parsed.permissions.iter().any(|p| p.optional && p.permission.to_string() == *g)).collect();
        self.widgets.insert(id, WidgetEntry { manifest: parsed, grants });
        Ok(())
    }

    /// Unregisters a widget and closes its instances.
    pub fn unregister_widget(&mut self, widget_id: &str) {
        self.widgets.remove(widget_id);
        self.instances.retain(|_, i| i.widget_id != widget_id);
    }

    pub fn manifest(&self, widget_id: &str) -> Option<&ParsedManifest> {
        self.widgets.get(widget_id).map(|w| &w.manifest)
    }

    /// Grants / revokes an optional (`?`) permission. Required permissions cannot be toggled
    /// and undeclared ones cannot be granted. The host persists grants and replays them here.
    pub fn set_grant(&mut self, widget_id: &str, permission: &str, granted: bool) -> Result<(), RpcError> {
        let w = self.widgets.get_mut(widget_id).ok_or_else(|| RpcError::new(ErrorCode::NotFound, "unknown widget"))?;
        let perm = Permission::parse(permission.strip_suffix('?').unwrap_or(permission))
            .ok_or_else(|| RpcError::bad_params("unknown permission"))?;
        let canonical = perm.to_string();
        if !w.manifest.permissions.iter().any(|p| p.optional && p.permission == perm) {
            return Err(RpcError::new(ErrorCode::PermissionDenied, "permission is not declared as optional")
                .with_permission(canonical));
        }
        if granted {
            w.grants.insert(canonical);
        } else {
            w.grants.remove(&canonical);
        }
        let states = Self::states(w);
        let wid = widget_id.to_owned();
        for (iid, _) in self.instances.iter().filter(|(_, i)| i.widget_id == wid) {
            self.outbox.push(OutboundEvent {
                instance_id: iid.clone(),
                message: HostMessage::Event(WidgetEvent::Permissions(states.clone())),
            });
        }
        Ok(())
    }

    pub fn grants(&self, widget_id: &str) -> Vec<String> {
        self.widgets.get(widget_id).map(|w| w.grants.iter().cloned().collect()).unwrap_or_default()
    }

    fn states(w: &WidgetEntry) -> Vec<PermissionState> {
        w.manifest
            .permissions
            .iter()
            .map(|p| {
                let s = p.permission.to_string();
                PermissionState { granted: !p.optional || w.grants.contains(&s), permission: s, optional: p.optional }
            })
            .collect()
    }

    /// Opens an instance (one per widget card; `instance_id` = card id) and returns the `ready`
    /// message to post once the SDK says `hello`. The shell provides size/theme/settings.
    pub fn open_instance(
        &mut self,
        widget_id: &str,
        instance_id: &str,
        size: WidgetSize,
        theme: BTreeMap<String, String>,
        settings: Value,
    ) -> Result<HostMessage, RpcError> {
        let w = self.widgets.get(widget_id).ok_or_else(|| RpcError::new(ErrorCode::NotFound, "unknown widget"))?;
        if instance_id.is_empty() || instance_id.len() > 128 {
            return Err(RpcError::bad_params("instance id must be 1..=128 bytes"));
        }
        let now = self.clock.now_ms();
        let l = self.limits;
        self.instances.insert(
            instance_id.to_owned(),
            Instance {
                widget_id: widget_id.to_owned(),
                open_url: Bucket::new(l.open_url, now),
                toast: Bucket::new(l.toast, now),
                fetch: Bucket::new(l.fetch, now),
                geo: Bucket::new(l.geo, now),
                watches: BTreeMap::new(),
                prompts: BTreeMap::new(),
            },
        );
        Ok(HostMessage::Ready(ReadyInfo {
            protocol: PROTOCOL_VERSION,
            widget_id: widget_id.to_owned(),
            instance_id: instance_id.to_owned(),
            size,
            theme,
            settings,
            permissions: Self::states(w),
        }))
    }

    pub fn close_instance(&mut self, instance_id: &str) {
        self.instances.remove(instance_id);
    }

    /// Events queued by the broker (storage watches, permission changes). Deliver each to its
    /// instance's port.
    pub fn take_events(&mut self) -> Vec<OutboundEvent> {
        std::mem::take(&mut self.outbox)
    }

    /// Tell watchers that `key` changed outside the broker (import, reset...).
    pub fn notify_storage_changed(&mut self, instance_id: &str, key: &str, value: &Value) {
        self.queue_storage_event(instance_id, key, value);
    }

    fn queue_storage_event(&mut self, instance_id: &str, key: &str, value: &Value) {
        let Some(inst) = self.instances.get(instance_id) else { return };
        for (wid, keys) in &inst.watches {
            if keys.as_ref().is_none_or(|k| k.contains(key)) {
                self.outbox.push(OutboundEvent {
                    instance_id: instance_id.to_owned(),
                    message: HostMessage::Event(WidgetEvent::Storage(StorageChange {
                        watch_id: *wid,
                        key: key.to_owned(),
                        value: value.clone(),
                    })),
                });
            }
        }
    }

    /// Handles one raw JSON message from an instance's port.
    pub fn handle_message(&mut self, instance_id: &str, raw: &str, host: &mut dyn HostServices) -> Reply {
        match parse_widget_message(raw) {
            Ok(WidgetMessage::Hello { .. }) => Reply::None, // the shell answers with the `ready` from open_instance
            Ok(WidgetMessage::Call { id, method, params }) => self.handle_call(instance_id, id, &method, params, host),
            Err(e) => {
                // Best effort: reply to the id if we can read it.
                let id = serde_json::from_str::<Value>(raw).ok().and_then(|v| v.get("id")?.as_u64()).and_then(|v| u32::try_from(v).ok());
                id.map_or(Reply::None, |id| Reply::Send(HostMessage::err(id, e)))
            }
        }
    }

    /// Handles one call. `instance_id` comes from the port binding, never from the message.
    pub fn handle_call(
        &mut self,
        instance_id: &str,
        id: u32,
        method: &str,
        params: Option<Value>,
        host: &mut dyn HostServices,
    ) -> Reply {
        if method == "permissions.request" {
            return match self.permission_request(instance_id, id, params) {
                Ok(r) => r,
                Err(e) => Reply::Send(HostMessage::err(id, e)),
            };
        }
        Reply::Send(match self.call(instance_id, method, params, host) {
            Ok(v) => HostMessage::ok(id, v),
            Err(e) => HostMessage::err(id, e),
        })
    }

    fn permission_request(&mut self, instance_id: &str, call_id: u32, params: Option<Value>) -> Result<Reply, RpcError> {
        let p: PermissionParams = parse(params)?;
        let inst = self.instances.get(instance_id).ok_or_else(|| RpcError::new(ErrorCode::NotReady, "instance closed"))?;
        let widget_id = inst.widget_id.clone();
        let w = self.widgets.get(&widget_id).ok_or_else(|| RpcError::new(ErrorCode::NotReady, "widget unregistered"))?;
        let perm = Permission::parse(&p.permission).ok_or_else(|| RpcError::bad_params("unknown permission"))?;
        let canonical = perm.to_string();
        let Some(spec) = w.manifest.permissions.iter().find(|s| s.permission == perm) else {
            return Err(RpcError::new(ErrorCode::PermissionDenied, "permission not declared in the manifest")
                .with_permission(canonical));
        };
        if !spec.optional || w.grants.contains(&canonical) {
            return Ok(Reply::Send(HostMessage::ok(call_id, json!({ "granted": true }))));
        }
        let inst = self.instances.get_mut(instance_id).expect("checked");
        if inst.prompts.len() >= 4 {
            return Err(RpcError::new(ErrorCode::RateLimited, "too many pending permission prompts"));
        }
        let request_id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        inst.prompts.insert(request_id, (call_id, canonical.clone()));
        Ok(Reply::Prompt { request_id, widget_id, permission: canonical })
    }

    /// Completes a [`Reply::Prompt`]: records the user's answer (`granted`) and returns the
    /// result to post to the instance (`None` if the instance/prompt is gone).
    pub fn resolve_prompt(&mut self, instance_id: &str, request_id: u32, granted: bool) -> Option<HostMessage> {
        let (call_id, perm) = self.instances.get_mut(instance_id)?.prompts.remove(&request_id)?;
        let widget_id = self.instances.get(instance_id)?.widget_id.clone();
        if granted {
            self.set_grant(&widget_id, &perm, true).ok()?;
        }
        Some(HostMessage::ok(call_id, json!({ "granted": granted })))
    }

    /// Authorizes a `net.fetch` call (instance open, URL allowed by an active `network:`
    /// permission, rate limit) **without** performing it. The caller runs the returned job on
    /// a worker of its choice and posts [`FetchJob::run`]'s message to the instance's port.
    pub fn begin_fetch(&mut self, instance_id: &str, call_id: u32, params: Option<Value>) -> Result<FetchJob, RpcError> {
        self.authorize(instance_id, "net.fetch")?;
        let p: FetchParams = parse(params)?;
        let widget_id = self.instances[instance_id].widget_id.clone();
        let (active, pending) = self.network_patterns(&widget_id);
        let l = self.limits;
        crate::net::check_url(&p.url, &active, &pending, &l.net)?;
        let now = self.clock.now_ms();
        let inst = self.instances.get_mut(instance_id).expect("authorized");
        if !inst.fetch.take(l.fetch, now) {
            return Err(RpcError::new(ErrorCode::RateLimited, "too many requests"));
        }
        Ok(FetchJob { call_id, params: p, active, pending, limits: l.net })
    }

    /// Pure authorization check (no host call): is `method` allowed for this instance right now?
    /// Network calls also need the URL; use [`crate::net::check_url`] for those.
    pub fn authorize(&self, instance_id: &str, method: &str) -> Result<(), RpcError> {
        let inst = self.instances.get(instance_id).ok_or_else(|| RpcError::new(ErrorCode::NotReady, "instance closed"))?;
        let w = self.widgets.get(&inst.widget_id).ok_or_else(|| RpcError::new(ErrorCode::NotReady, "widget unregistered"))?;
        let needed = match method {
            m if m.starts_with("storage.") => Some(Permission::Storage),
            "browser.history.search" => Some(Permission::History),
            "browser.downloads.list" => Some(Permission::Downloads),
            "browser.audio.list" | "browser.audio.control" => Some(Permission::Audio),
            "geo.current" => Some(Permission::Geolocation),
            "system.metrics" => Some(Permission::System),
            "net.fetch" | "settings.get" | "theme.tokens" | "ui.openUrl" | "ui.toast" | "permissions.query"
            | "permissions.request" => None,
            _ => return Err(RpcError::new(ErrorCode::UnknownMethod, format!("unknown method `{method}`"))),
        };
        if method.starts_with("storage.") && !METHODS.iter().any(|(m, _, _)| *m == method) {
            return Err(RpcError::new(ErrorCode::UnknownMethod, format!("unknown method `{method}`")));
        }
        if let Some(perm) = needed {
            let name = perm.to_string();
            match w.manifest.permissions.iter().find(|p| p.permission == perm) {
                None => {
                    return Err(RpcError::new(ErrorCode::PermissionDenied, format!("the manifest does not declare `{name}`"))
                        .with_permission(name));
                }
                Some(p) if p.optional && !w.grants.contains(&name) => {
                    return Err(RpcError::new(ErrorCode::PermissionRequired, format!("`{name}` has not been granted"))
                        .with_permission(name));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    fn call(&mut self, instance_id: &str, method: &str, params: Option<Value>, host: &mut dyn HostServices) -> Result<Value, RpcError> {
        self.authorize(instance_id, method)?;
        let now = self.clock.now_ms();
        let l = self.limits;
        let widget_id = self.instances[instance_id].widget_id.clone();
        match method {
            "storage.get" => {
                let p: StorageKeyParams = parse(params)?;
                self.check_key(&p.key)?;
                Ok(host.storage_get(instance_id, &p.key)?.unwrap_or(Value::Null))
            }
            "storage.set" => {
                let p: StorageSetParams = parse(params)?;
                self.check_key(&p.key)?;
                let size = serde_json::to_string(&p.value).map_err(|e| RpcError::bad_params(e.to_string()))?.len();
                if size > l.storage_max_value_bytes {
                    return Err(RpcError::new(ErrorCode::QuotaExceeded, "value too large"));
                }
                let all = host.storage_all(instance_id)?;
                let used: usize = all.iter().map(|(k, v)| k.len() + v.to_string().len()).sum();
                let old = all.get(&p.key).map_or(0, |v| p.key.len() + v.to_string().len());
                if !all.contains_key(&p.key) && all.len() >= l.storage_max_keys {
                    return Err(RpcError::new(ErrorCode::QuotaExceeded, "too many keys"));
                }
                if used - old + p.key.len() + size > l.storage_quota_bytes {
                    return Err(RpcError::new(ErrorCode::QuotaExceeded, "storage quota exceeded"));
                }
                host.storage_set(instance_id, &p.key, &p.value)?;
                self.queue_storage_event(instance_id, &p.key, &p.value);
                Ok(Value::Null)
            }
            "storage.delete" => {
                let p: StorageKeyParams = parse(params)?;
                self.check_key(&p.key)?;
                host.storage_delete(instance_id, &p.key)?;
                self.queue_storage_event(instance_id, &p.key, &Value::Null);
                Ok(Value::Null)
            }
            "storage.keys" => {
                let _: EmptyParams = parse(params)?;
                Ok(json!(host.storage_all(instance_id)?.into_keys().collect::<Vec<_>>()))
            }
            "storage.watch" => {
                let p: StorageWatchParams = parse(params)?;
                if let Some(keys) = &p.keys {
                    for k in keys {
                        self.check_key(k)?;
                    }
                }
                let watch_id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1).max(1);
                let inst = self.instances.get_mut(instance_id).expect("authorized");
                if inst.watches.len() >= l.max_watches {
                    return Err(RpcError::new(ErrorCode::QuotaExceeded, "too many watches"));
                }
                inst.watches.insert(watch_id, p.keys.map(|k| k.into_iter().collect()));
                to_value(WatchResult { watch_id })
            }
            "storage.unwatch" => {
                let p: UnwatchParams = parse(params)?;
                self.instances.get_mut(instance_id).expect("authorized").watches.remove(&p.watch_id);
                Ok(Value::Null)
            }
            "net.fetch" => {
                let p: FetchParams = parse(params)?;
                let (active, pending) = self.network_patterns(&widget_id);
                // Check the target before spending rate-limit tokens on a call that is refused anyway.
                crate::net::check_url(&p.url, &active, &pending, &l.net)?;
                let inst = self.instances.get_mut(instance_id).expect("authorized");
                if !inst.fetch.take(l.fetch, now) {
                    return Err(RpcError::new(ErrorCode::RateLimited, "too many requests"));
                }
                to_value(fetch(&p, &active, &pending, &l.net, host, self.clock.as_ref())?)
            }
            "settings.get" => {
                let _: EmptyParams = parse(params)?;
                host.settings(instance_id)
            }
            "theme.tokens" => {
                let _: EmptyParams = parse(params)?;
                to_value(host.theme_tokens()?)
            }
            "ui.openUrl" => {
                let p: OpenUrlParams = parse(params)?;
                let url = url::Url::parse(&p.url).map_err(|_| RpcError::bad_params("invalid URL"))?;
                if !matches!(url.scheme(), "http" | "https") || !sl_core::is_web_url(url.as_str()) {
                    return Err(RpcError::new(ErrorCode::PermissionDenied, "only http(s) URLs can be opened"));
                }
                if !url.username().is_empty() || url.password().is_some() || p.url.len() > 2048 {
                    return Err(RpcError::bad_params("URL with credentials or too long"));
                }
                let inst = self.instances.get_mut(instance_id).expect("authorized");
                if !inst.open_url.take(l.open_url, now) {
                    return Err(RpcError::new(ErrorCode::RateLimited, "openUrl is rate limited"));
                }
                host.open_url(&widget_id, url.as_str())?;
                Ok(Value::Null)
            }
            "ui.toast" => {
                let p: ToastParams = parse(params)?;
                let msg: String = p.message.chars().filter(|c| !c.is_control()).collect();
                if msg.trim().is_empty() || msg.chars().count() > l.max_toast_chars {
                    return Err(RpcError::bad_params(format!("toast message must be 1..={} characters", l.max_toast_chars)));
                }
                let inst = self.instances.get_mut(instance_id).expect("authorized");
                if !inst.toast.take(l.toast, now) {
                    return Err(RpcError::new(ErrorCode::RateLimited, "toast is rate limited"));
                }
                host.toast(&widget_id, &msg, p.kind.unwrap_or_default())?;
                Ok(Value::Null)
            }
            "browser.history.search" => {
                let p: HistorySearchParams = parse(params)?;
                let q = p.query.unwrap_or_default();
                if q.len() > 256 {
                    return Err(RpcError::bad_params("query too long"));
                }
                to_value(host.history_search(&q, p.limit.unwrap_or(20).clamp(1, l.max_history_limit))?)
            }
            "browser.downloads.list" => {
                let p: LimitParams = parse(params)?;
                to_value(host.downloads_list(p.limit.unwrap_or(20).clamp(1, l.max_history_limit))?)
            }
            "browser.audio.list" => {
                let _: EmptyParams = parse(params)?;
                to_value(host.audio_list()?)
            }
            "browser.audio.control" => {
                let p: AudioControlParams = parse(params)?;
                if p.tile_id.is_empty() || p.tile_id.len() > 128 {
                    return Err(RpcError::bad_params("invalid tile id"));
                }
                host.audio_control(&p.tile_id, p.action)?;
                Ok(Value::Null)
            }
            "geo.current" => {
                let _: EmptyParams = parse(params)?;
                let inst = self.instances.get_mut(instance_id).expect("authorized");
                if !inst.geo.take(l.geo, now) {
                    return Err(RpcError::new(ErrorCode::RateLimited, "geolocation is rate limited"));
                }
                to_value(host.geolocation()?)
            }
            "system.metrics" => {
                let _: EmptyParams = parse(params)?;
                to_value(host.system_metrics()?)
            }
            "permissions.query" => {
                let _: EmptyParams = parse(params)?;
                to_value(Self::states(&self.widgets[&widget_id]))
            }
            _ => Err(RpcError::new(ErrorCode::UnknownMethod, format!("unknown method `{method}`"))),
        }
    }

    fn check_key(&self, key: &str) -> Result<(), RpcError> {
        if key.is_empty() || key.len() > self.limits.storage_max_key_len || key.chars().any(char::is_control) {
            return Err(RpcError::bad_params(format!("storage keys must be 1..={} bytes", self.limits.storage_max_key_len)));
        }
        Ok(())
    }

    /// `(active, pending)` network patterns for a widget.
    fn network_patterns(&self, widget_id: &str) -> (Vec<HostPattern>, Vec<HostPattern>) {
        let mut active = Vec::new();
        let mut pending = Vec::new();
        if let Some(w) = self.widgets.get(widget_id) {
            for p in &w.manifest.permissions {
                if let Permission::Network(hp) = &p.permission {
                    if !p.optional || w.grants.contains(&p.permission.to_string()) {
                        active.push(hp.clone());
                    } else {
                        pending.push(hp.clone());
                    }
                }
            }
        }
        (active, pending)
    }
}
