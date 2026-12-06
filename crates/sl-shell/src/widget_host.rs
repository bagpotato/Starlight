//! Widget platform host (PLAN.md §8.2, `crates/sl-widgets/README.md`): installs packages,
//! serves them (`WidgetResources`, shared with the engine), runs the permission broker and
//! implements `HostServices` on a worker thread (`sl-widgets`), so `net.fetch` and package
//! I/O never block the UI thread.
//!
//! State kept in sl-core: packages in `widget_packages` (+ `widget_state` for `sl.storage`);
//! host-owned keys in `settings`: [`DEV_MODE_KEY`], [`SIGNERS_KEY`] (TOFU signer pins) and
//! [`GRANTS_KEY`] (granted optional permissions). The UI cannot write `sl.*` keys.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};
use sl_core::Store;
use sl_ipc::{
    Event, Method, RpcError, UiLayer, WIDGET_PROMPT_ID_BASE, WidgetInstallSource, WidgetOpenUrl, WidgetPackageInfo,
    WidgetPermissionInfo, WidgetPermissionPrompt, WidgetPortMessage, WidgetToast, WidgetsChanged, WidgetsState, codes,
};
use sl_widgets::rpc::{
    AudioAction, AudioTile, DownloadItem, ErrorCode, GeoPosition, HistoryItem, RpcError as WRpcError, SystemMetrics,
    ToastKind, WidgetSize,
};
use sl_widgets::{
    Broker, HopRequest, HopResponse, HostServices, NetIo, PackageError, PackageLimits, ParsedManifest, Reply,
    TrustPolicy, VerifiedPackage, WidgetResources, check_signer_pin, parse_manifest, read_folder, read_slw,
};

/// `bool`: developer mode (unsigned folders + dev keys).
pub const DEV_MODE_KEY: &str = "sl.widgets.developerMode";
/// `{ id: base64 key | null }`: signer pinned at install (null = unsigned dev package).
pub const SIGNERS_KEY: &str = "sl.widgets.signers";
/// `{ id: [permission] }`: granted optional permissions.
pub const GRANTS_KEY: &str = "sl.widgets.grants";
/// File with developer signing keys (one base64 ed25519 public key per line, `#` comments),
/// in the data directory. Trusted **only** in developer mode.
pub const DEV_KEYS_FILE: &str = "widget-dev-keys.txt";
/// Largest message relayed from a widget port.
const MAX_PORT_MESSAGE: usize = sl_widgets::rpc::MAX_MESSAGE_BYTES;

/// Host-owned settings keys the UI may not write (`store.settings.setKey/removeKey`).
pub fn is_host_setting(key: &str) -> bool {
    key.starts_with("sl.")
}

/// Audible tile tracked by the bridge: the public `AudioTile` plus its owning profile.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioEntry {
    pub profile_id: String,
    pub tile: AudioTile,
}

/// Audible tiles, maintained by the bridge from `tile.audio` / `tile.title` events.
pub type AudioMap = Arc<Mutex<BTreeMap<String, AudioEntry>>>;

/// Something the UI thread must do for the widget host.
#[derive(Debug)]
pub enum WDone {
    Reply { layer: UiLayer, id: u64, result: Result<Value, RpcError> },
    Event(Event),
    /// `sl.browser.audio.control` on a tile.
    Audio { tile: String, action: AudioAction },
}

fn wrpc(code: ErrorCode, m: &str) -> WRpcError {
    WRpcError::new(code, m.to_owned())
}

fn core_err(e: sl_core::Error) -> WRpcError {
    tracing::debug!("widgets (sl-core): {e}");
    wrpc(ErrorCode::Internal, "storage error")
}

fn pkg_err(e: PackageError) -> RpcError {
    tracing::info!("instalación de widget rechazada: {e}");
    RpcError::new(e.code(), e.to_string())
}

fn ipc_core_err(e: sl_core::Error) -> RpcError {
    RpcError::from(e)
}

/// One open widget instance (card).
#[derive(Debug, Clone)]
struct Instance {
    widget: String,
    settings: Value,
    /// Profile of the card's space (`sl.browser.history/downloads` read only that profile).
    profile: String,
    /// The card is in a private space: browser data services return nothing and
    /// `sl.storage.*` stays ephemeral in memory.
    private: bool,
    /// Gallery preview (`preview-*`): read-only storage, no UI side effects.
    preview: bool,
    /// Ephemeral `sl.storage.*` state when `private == true` (never touches SQLite).
    ephemeral: BTreeMap<String, Value>,
}

fn preview_denied() -> WRpcError {
    wrpc(ErrorCode::PermissionDenied, "read-only preview")
}

/// `HostServices` + `NetIo` for the broker (runs on the widget thread).
pub struct Host {
    store: Arc<Mutex<Store>>,
    instances: HashMap<String, Instance>,
    theme: BTreeMap<String, String>,
    /// Card whose message is being handled (for openUrl / toast).
    current: Option<String>,
    out: Vec<WDone>,
    net: Box<dyn NetIo + Send>,
    audio: AudioMap,
    geo: Box<dyn Fn() -> Result<GeoPosition, WRpcError> + Send>,
    system: Box<dyn FnMut() -> Result<SystemMetrics, WRpcError> + Send>,
}

impl Host {
    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is_preview(&self, instance_id: &str) -> bool {
        sl_ipc::is_preview_card(instance_id) || self.instances.get(instance_id).is_some_and(|i| i.preview)
    }

    /// Profile whose browser data the current call may read (`None` = private: nothing).
    fn data_profile(&self) -> Option<String> {
        let inst = self.current.as_ref().and_then(|c| self.instances.get(c));
        match inst {
            Some(i) if i.private => None,
            Some(i) => Some(i.profile.clone()),
            None if self.current.is_some() => None,
            None => Some(sl_core::DEFAULT_PROFILE_ID.to_owned()),
        }
    }
}

impl NetIo for Host {
    fn resolve(&mut self, host: &str, port: u16) -> std::io::Result<Vec<std::net::IpAddr>> {
        self.net.resolve(host, port)
    }
    fn send(&mut self, req: &HopRequest) -> Result<HopResponse, WRpcError> {
        self.net.send(req)
    }
}

impl HostServices for Host {
    fn storage_get(&mut self, instance_id: &str, key: &str) -> Result<Option<Value>, WRpcError> {
        if let Some(inst) = self.instances.get(instance_id)
            && inst.private
        {
            return Ok(inst.ephemeral.get(key).cloned());
        }
        self.store().widget_state().get(instance_id, key).map_err(core_err)
    }
    fn storage_set(&mut self, instance_id: &str, key: &str, value: &Value) -> Result<(), WRpcError> {
        if self.is_preview(instance_id) {
            return Err(preview_denied());
        }
        if let Some(inst) = self.instances.get_mut(instance_id)
            && inst.private
        {
            inst.ephemeral.insert(key.to_owned(), value.clone());
            return Ok(());
        }
        self.store().widget_state().set(instance_id, key, value).map_err(core_err)
    }
    fn storage_delete(&mut self, instance_id: &str, key: &str) -> Result<(), WRpcError> {
        if self.is_preview(instance_id) {
            return Err(preview_denied());
        }
        if let Some(inst) = self.instances.get_mut(instance_id)
            && inst.private
        {
            inst.ephemeral.remove(key);
            return Ok(());
        }
        self.store().widget_state().delete(instance_id, key).map_err(core_err)
    }
    fn storage_all(&mut self, instance_id: &str) -> Result<BTreeMap<String, Value>, WRpcError> {
        if let Some(inst) = self.instances.get(instance_id)
            && inst.private
        {
            return Ok(inst.ephemeral.clone());
        }
        self.store().widget_state().all(instance_id).map_err(core_err)
    }
    fn settings(&mut self, instance_id: &str) -> Result<Value, WRpcError> {
        Ok(self.instances.get(instance_id).map(|i| i.settings.clone()).unwrap_or_else(|| json!({})))
    }
    fn theme_tokens(&mut self) -> Result<BTreeMap<String, String>, WRpcError> {
        Ok(self.theme.clone())
    }
    fn open_url(&mut self, widget_id: &str, url: &str) -> Result<(), WRpcError> {
        let card_id = self.current.clone().ok_or_else(|| wrpc(ErrorCode::NotReady, "no instance"))?;
        if self.is_preview(&card_id) {
            return Err(preview_denied());
        }
        self.out.push(WDone::Event(Event::WidgetOpenUrl(WidgetOpenUrl {
            card_id,
            widget_id: widget_id.to_owned(),
            url: url.to_owned(),
        })));
        Ok(())
    }
    fn toast(&mut self, widget_id: &str, message: &str, kind: ToastKind) -> Result<(), WRpcError> {
        let card_id = self.current.clone().ok_or_else(|| wrpc(ErrorCode::NotReady, "no instance"))?;
        if self.is_preview(&card_id) {
            return Err(preview_denied());
        }
        let kind = serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
        self.out.push(WDone::Event(Event::WidgetToast(WidgetToast {
            card_id,
            widget_id: widget_id.to_owned(),
            message: message.to_owned(),
            kind,
        })));
        Ok(())
    }
    fn history_search(&mut self, query: &str, limit: u32) -> Result<Vec<HistoryItem>, WRpcError> {
        let q = sl_core::HistoryQuery {
            text: Some(query.to_owned()).filter(|q| !q.is_empty()),
            limit: Some(limit),
            ..Default::default()
        };
        let Some(profile) = self.data_profile() else { return Ok(vec![]) };
        let rows = self.store().history().query(&profile, &q).map_err(core_err)?;
        Ok(rows
            .into_iter()
            .map(|h| HistoryItem { title: h.title.unwrap_or_default(), url: h.url, visited_at: h.visit_time as f64 })
            .collect())
    }
    fn downloads_list(&mut self, limit: u32) -> Result<Vec<DownloadItem>, WRpcError> {
        let Some(profile) = self.data_profile() else { return Ok(vec![]) };
        let rows = self.store().downloads().list(&profile).map_err(core_err)?;
        Ok(rows
            .into_iter()
            .take(limit as usize)
            .map(|d| DownloadItem {
                file_name: Path::new(&d.file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                state: serde_json::to_value(d.state).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
                received_bytes: d.received as f64,
                total_bytes: d.total.map(|t| t as f64),
                id: d.id,
            })
            .collect())
    }
    fn audio_list(&mut self) -> Result<Vec<AudioTile>, WRpcError> {
        if self.current.as_deref().is_some_and(|c| self.is_preview(c)) {
            return Ok(vec![]);
        }
        let Some(profile) = self.data_profile() else {
            return Ok(vec![]);
        };
        let map = self.audio.lock().unwrap_or_else(|e| e.into_inner());
        Ok(map.values().filter(|e| e.profile_id == profile).map(|e| e.tile.clone()).collect())
    }
    fn audio_control(&mut self, tile_id: &str, action: AudioAction) -> Result<(), WRpcError> {
        if self.current.as_deref().is_some_and(|c| self.is_preview(c)) {
            return Err(preview_denied());
        }
        let Some(profile) = self.data_profile() else {
            return Err(wrpc(ErrorCode::PermissionDenied, "audio control is not allowed in private spaces"));
        };
        let allowed = self
            .audio
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(tile_id)
            .is_some_and(|e| e.profile_id == profile);
        if !allowed {
            return Err(wrpc(ErrorCode::NotFound, "no audible card with that id"));
        }
        self.out.push(WDone::Audio { tile: tile_id.to_owned(), action });
        Ok(())
    }
    fn geolocation(&mut self) -> Result<GeoPosition, WRpcError> {
        (self.geo)()
    }
    fn system_metrics(&mut self) -> Result<SystemMetrics, WRpcError> {
        (self.system)()
    }
}

/// Everything about widgets that runs on the worker thread. Plain struct: unit-tested with
/// an in-memory store and temporary folders.
pub struct WidgetCore {
    store: Arc<Mutex<Store>>,
    root: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    broker: Broker,
    resources: Arc<RwLock<WidgetResources>>,
    host: Host,
    /// UI prompt id -> (card id, broker request id).
    prompts: HashMap<u64, (String, u32)>,
    next_prompt: u64,
    /// `net.fetch` runs here instead of on this thread (`None`: inline, tests).
    fetch_pool: Option<crate::widget_pool::FetchPool>,
}

/// Construction parameters of [`WidgetCore`].
pub struct CoreDeps {
    pub store: Arc<Mutex<Store>>,
    pub root: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub resources: Arc<RwLock<WidgetResources>>,
    pub net: Box<dyn NetIo + Send>,
    pub audio: AudioMap,
    pub geo: Box<dyn Fn() -> Result<GeoPosition, WRpcError> + Send>,
    pub system: Box<dyn FnMut() -> Result<SystemMetrics, WRpcError> + Send>,
    pub fetch_pool: Option<crate::widget_pool::FetchPool>,
}

fn key_b64(k: &[u8; 32]) -> String {
    B64.encode(k)
}

fn key_from_b64(s: &str) -> Option<[u8; 32]> {
    B64.decode(s.trim()).ok()?.try_into().ok()
}

/// Defaults of a manifest's settings JSON Schema (`properties.*.default`).
pub fn schema_defaults(schema: Option<&Value>) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(props) = schema.and_then(|s| s.get("properties")).and_then(Value::as_object) {
        for (k, p) in props {
            if let Some(d) = p.get("default") {
                out.insert(k.clone(), d.clone());
            }
        }
    }
    Value::Object(out)
}

impl WidgetCore {
    pub fn new(deps: CoreDeps) -> Self {
        let host = Host {
            store: deps.store.clone(),
            instances: HashMap::new(),
            theme: BTreeMap::new(),
            current: None,
            out: Vec::new(),
            net: deps.net,
            audio: deps.audio,
            geo: deps.geo,
            system: deps.system,
        };
        let mut core = Self {
            store: deps.store,
            root: deps.root,
            data_dir: deps.data_dir,
            broker: Broker::default(),
            resources: deps.resources,
            host,
            prompts: HashMap::new(),
            next_prompt: 0,
            fetch_pool: deps.fetch_pool,
        };
        core.load_installed();
        core
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The store shared with the other workers (for `builtin_widgets`).
    pub(crate) fn shared_store(&self) -> Arc<Mutex<Store>> {
        self.store.clone()
    }

    fn setting(&self, key: &str) -> Option<Value> {
        self.store().settings().get_json(key).ok().flatten()
    }

    fn set_setting(&self, key: &str, v: &Value) -> Result<(), RpcError> {
        self.store().settings().set_json(key, v).map_err(ipc_core_err)
    }

    pub fn developer_mode(&self) -> bool {
        self.setting(DEV_MODE_KEY).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    fn signers(&self) -> serde_json::Map<String, Value> {
        self.setting(SIGNERS_KEY).and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }

    /// Pinned signer of an installed package (`None` = unsigned or unknown).
    pub fn pinned_signer(&self, id: &str) -> Option<[u8; 32]> {
        self.signers().get(id).and_then(Value::as_str).and_then(key_from_b64)
    }

    fn grants_map(&self) -> serde_json::Map<String, Value> {
        self.setting(GRANTS_KEY).and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }

    fn persist_grants(&self, id: &str) -> Result<(), RpcError> {
        let mut m = self.grants_map();
        let g = self.broker.grants(id);
        if g.is_empty() {
            m.remove(id);
        } else {
            m.insert(id.to_owned(), json!(g));
        }
        self.set_setting(GRANTS_KEY, &Value::Object(m))
    }

    /// Developer keys from [`DEV_KEYS_FILE`] (only used in developer mode).
    fn dev_keys(&self) -> Vec<[u8; 32]> {
        let Some(dir) = &self.data_dir else { return vec![] };
        let Ok(text) = std::fs::read_to_string(dir.join(DEV_KEYS_FILE)) else { return vec![] };
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                let k = key_from_b64(l);
                if k.is_none() {
                    tracing::warn!("{DEV_KEYS_FILE}: clave no válida ignorada");
                }
                k
            })
            .collect()
    }

    /// Mounts and registers every installed, enabled package and replays grants.
    fn load_installed(&mut self) {
        let pkgs = match self.store().widget_packages().list() {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("no se pudieron leer los widgets instalados: {e}");
                return;
            }
        };
        let grants = self.grants_map();
        for p in pkgs.into_iter().filter(|p| p.enabled) {
            match self.activate(&p.manifest, Path::new(&p.installed_path)) {
                Ok(()) => {
                    for g in grants.get(&p.id).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                        if let Err(e) = self.broker.set_grant(&p.id, g, true) {
                            tracing::debug!(widget = %p.id, "permiso guardado no aplicable: {e}");
                        }
                    }
                }
                Err(e) => tracing::warn!(widget = %p.id, "widget instalado no cargado: {e}"),
            }
        }
        self.broker.take_events();
        tracing::info!(widgets = self.list_state().packages.len(), "widgets cargados");
    }

    fn activate(&mut self, manifest: &Value, dir: &Path) -> Result<(), String> {
        let parsed = parse_manifest(manifest).map_err(|e| e.to_string())?;
        warn_unknown_keys(&parsed);
        self.resources.write().unwrap_or_else(|e| e.into_inner()).mount(&parsed, dir).map_err(|e| e.to_string())?;
        self.broker.register_widget(manifest).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn deactivate(&mut self, id: &str) {
        self.resources.write().unwrap_or_else(|e| e.into_inner()).unmount(id);
        self.broker.unregister_widget(id);
        self.host.instances.retain(|_, i| i.widget != id);
    }

    fn info(&self, p: &sl_core::WidgetPackage, signers: &serde_json::Map<String, Value>) -> Option<WidgetPackageInfo> {
        let parsed = parse_manifest(&p.manifest).ok()?;
        let m = &parsed.manifest;
        let grants = self.grants_map();
        let granted: Vec<&str> =
            grants.get(&p.id).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        let size = m.size.as_ref();
        Some(WidgetPackageInfo {
            id: p.id.clone(),
            name: m.name.clone(),
            version: p.version.clone(),
            description: m.description.clone(),
            kind: serde_json::to_value(m.kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
            enabled: p.enabled,
            default_size: size.map_or([2, 2], |s| s.default),
            min_size: [size.and_then(|s| s.min_w).unwrap_or(1), size.and_then(|s| s.min_h).unwrap_or(1)],
            permissions: parsed
                .permissions
                .iter()
                .map(|s| {
                    let name = s.permission.to_string();
                    WidgetPermissionInfo { granted: !s.optional || granted.contains(&name.as_str()), permission: name, optional: s.optional }
                })
                .collect(),
            signer: signers.get(&p.id).and_then(Value::as_str).map(str::to_owned),
            installed_at: p.installed_at,
            ignored_keys: parsed.unknown_keys(),
            default_settings: schema_defaults(m.settings.as_ref()),
        })
    }

    pub fn list_state(&self) -> WidgetsState {
        let signers = self.signers();
        let pkgs = self.store().widget_packages().list().unwrap_or_default();
        WidgetsState {
            developer_mode: self.developer_mode(),
            packages: pkgs.iter().filter_map(|p| self.info(p, &signers)).collect(),
        }
    }

    fn changed(&mut self) {
        let state = self.list_state();
        self.host.out.push(WDone::Event(Event::WidgetsChanged(WidgetsChanged { state })));
    }

    /// read → verify (trusted: dev keys in developer mode + the key pinned for this id) →
    /// signer pin check → copy under the root → sl-core record → mount.
    pub fn install(&mut self, source: WidgetInstallSource, path: &Path) -> Result<WidgetPackageInfo, RpcError> {
        if self.root.is_none() {
            return Err(RpcError::new(codes::UNSUPPORTED, "no hay carpeta de widgets"));
        }
        let limits = PackageLimits::default();
        let pkg = match source {
            WidgetInstallSource::Slw => read_slw(path, &limits),
            WidgetInstallSource::Folder => read_folder(path, &limits),
        }
        .map_err(pkg_err)?;
        warn_unknown_keys(&pkg.manifest);
        let id = pkg.manifest.id().to_owned();
        let dev = self.developer_mode();
        // Factory ids are reserved for `builtin_widgets` (outside developer mode).
        crate::builtin_widgets::check_external_id(&id, dev)?;
        let mut trusted_keys = if dev { self.dev_keys() } else { vec![] };
        trusted_keys.extend(self.installed_pin(&id)?);
        let verified = pkg.verify(&TrustPolicy { developer_mode: dev, trusted_keys }).map_err(pkg_err)?;
        self.install_verified(verified)
    }

    /// Signer pinned for `id` if it is installed (`None`: not installed, or unsigned).
    pub(crate) fn installed_pin(&self, id: &str) -> Result<Option<[u8; 32]>, RpcError> {
        let installed = self.store().widget_packages().get(id).map_err(ipc_core_err)?.is_some();
        Ok(if installed { self.pinned_signer(id) } else { None })
    }

    /// Second half of [`Self::install`] for a package whose signature (or trust exemption)
    /// the caller already checked: signer pin check → copy under the root → sl-core record →
    /// mount. Also used by `builtin_widgets` for the factory packages.
    pub(crate) fn install_verified(&mut self, verified: VerifiedPackage) -> Result<WidgetPackageInfo, RpcError> {
        let root = self.root.clone().ok_or_else(|| RpcError::new(codes::UNSUPPORTED, "no hay carpeta de widgets"))?;
        let id = verified.manifest.id().to_owned();
        let pinned = self.installed_pin(&id)?;
        check_signer_pin(pinned, verified.signer).map_err(pkg_err)?;
        let inst = sl_widgets::install(&verified, &root).map_err(pkg_err)?;
        let path_str = inst.path.to_str().ok_or_else(|| RpcError::new(codes::INTERNAL, "ruta no UTF-8"))?.to_owned();
        let rec = self.store().widget_packages().install_in(&inst.manifest, &path_str, &root).map_err(ipc_core_err)?;
        let mut signers = self.signers();
        // The first signature becomes the pin; an unsigned dev install keeps `null`.
        let pin = verified.signer.or(pinned).map(|k| Value::String(key_b64(&k))).unwrap_or(Value::Null);
        signers.insert(id.clone(), pin);
        self.set_setting(SIGNERS_KEY, &Value::Object(signers.clone()))?;
        if rec.enabled {
            self.deactivate(&id);
            self.activate(&inst.manifest, Path::new(&rec.installed_path)).map_err(|e| RpcError::new(codes::INTERNAL, e))?;
            for g in self.grants_map().get(&id).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                let _ = self.broker.set_grant(&id, g, true);
            }
            self.broker.take_events();
            // Grants for permissions the new version no longer declares are dropped.
            self.persist_grants(&id)?;
        }
        tracing::info!(widget = %id, version = %rec.version, signed = verified.signer.is_some(), "widget instalado");
        let info = self.info(&rec, &signers).ok_or_else(|| RpcError::new(codes::INTERNAL, "manifiesto no válido"))?;
        self.changed();
        Ok(info)
    }

    fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), RpcError> {
        self.store().widget_packages().set_enabled(id, enabled).map_err(ipc_core_err)?;
        if enabled {
            let p = self.store().widget_packages().require(id).map_err(ipc_core_err)?;
            self.deactivate(id);
            self.activate(&p.manifest, Path::new(&p.installed_path)).map_err(|e| RpcError::new(codes::INTERNAL, e))?;
            for g in self.grants_map().get(id).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                let _ = self.broker.set_grant(id, g, true);
            }
            self.broker.take_events();
        } else {
            self.deactivate(id);
        }
        self.changed();
        Ok(())
    }

    fn uninstall(&mut self, id: &str) -> Result<(), RpcError> {
        let p = self.store().widget_packages().require(id).map_err(ipc_core_err)?;
        self.deactivate(id);
        self.store().widget_packages().uninstall(id).map_err(ipc_core_err)?;
        // Remove the files, but only a directory that really is under our root.
        if let Some(root) = &self.root
            && let Ok(dir) = sl_core::resolve_under_root(&p.installed_path, root)
            && let Err(e) = std::fs::remove_dir_all(&dir)
        {
            tracing::warn!(widget = %id, "no se pudieron borrar los archivos del widget: {e}");
        }
        let mut signers = self.signers();
        signers.remove(id);
        self.set_setting(SIGNERS_KEY, &Value::Object(signers))?;
        let mut grants = self.grants_map();
        grants.remove(id);
        self.set_setting(GRANTS_KEY, &Value::Object(grants))?;
        self.changed();
        Ok(())
    }

    fn set_grant(&mut self, id: &str, permission: &str, granted: bool) -> Result<(), RpcError> {
        self.broker.set_grant(id, permission, granted).map_err(|e| RpcError::new(codes::BAD_PARAMS, e.message))?;
        self.persist_grants(id)?;
        self.flush_broker_events();
        self.changed();
        Ok(())
    }

    fn flush_broker_events(&mut self) {
        for ev in self.broker.take_events() {
            match serde_json::to_value(&ev.message) {
                Ok(message) => self
                    .host
                    .out
                    .push(WDone::Event(Event::WidgetMessage(WidgetPortMessage { card_id: ev.instance_id, message }))),
                Err(e) => tracing::warn!("evento de widget no serializable: {e}"),
            }
        }
    }

    /// Handles one `widget.*` / `widgets.*` method. Returns the reply; side effects (events
    /// for the UI, audio commands) are collected in [`Self::take_out`].
    pub fn handle(&mut self, m: Method) -> Result<Value, RpcError> {
        let to = |v: Result<Value, serde_json::Error>| v.map_err(|e| RpcError::new(codes::INTERNAL, e.to_string()));
        match m {
            Method::WidgetOpen(p) => {
                if !sl_ipc::is_valid_tile_id(&p.card_id) {
                    return Err(RpcError::new(codes::BAD_PARAMS, "id de tarjeta no válido"));
                }
                if !p.settings.is_object() && !p.settings.is_null() {
                    return Err(RpcError::new(codes::BAD_PARAMS, "settings debe ser un objeto"));
                }
                let settings = if p.settings.is_null() { json!({}) } else { p.settings };
                if !p.theme.is_empty() {
                    self.host.theme = sanitize_theme(p.theme);
                }
                let size = WidgetSize { w: p.size.w, h: p.size.h, width_px: p.size.width_px, height_px: p.size.height_px };
                let profile = p.profile_id.clone().unwrap_or_else(|| sl_core::DEFAULT_PROFILE_ID.to_owned());
                if !sl_core::is_valid_package_id(&profile) {
                    return Err(RpcError::new(codes::BAD_PARAMS, "perfil no válido"));
                }
                let ready = self
                    .broker
                    .open_instance(&p.widget_id, &p.card_id, size, self.host.theme.clone(), settings.clone())
                    .map_err(|e| RpcError::new(codes::NOT_FOUND, e.message))?;
                tracing::info!(card = %p.card_id, widget = %p.widget_id, "instancia de widget abierta");
                let preview = sl_ipc::is_preview_card(&p.card_id);
                let mut private = p.private.unwrap_or(false);
                if !private
                    && let Ok(Some(prof)) = self.store().profiles().get(&profile)
                {
                    private = prof.private;
                }
                self.host.instances.insert(
                    p.card_id.clone(),
                    Instance { widget: p.widget_id, settings, profile, private, preview, ephemeral: BTreeMap::new() },
                );
                self.prompts.retain(|_, (c, _)| *c != p.card_id);
                to(serde_json::to_value(&ready))
            }
            Method::WidgetMessage(p) => {
                let raw = serde_json::to_string(&p.message).map_err(|e| RpcError::new(codes::BAD_PARAMS, e.to_string()))?;
                if raw.len() > MAX_PORT_MESSAGE {
                    return Err(RpcError::new(codes::BAD_PARAMS, "mensaje demasiado grande"));
                }
                if let Some(r) = self.try_pooled_fetch(&p.card_id, &p.message) {
                    return r;
                }
                self.host.current = Some(p.card_id.clone());
                let reply = self.broker.handle_message(&p.card_id, &raw, &mut self.host);
                self.host.current = None;
                self.flush_broker_events();
                match reply {
                    Reply::Send(msg) => to(serde_json::to_value(&msg)),
                    Reply::None => Ok(Value::Null),
                    // Previews never ask the user anything.
                    Reply::Prompt { request_id, .. } if self.host.is_preview(&p.card_id) => {
                        match self.broker.resolve_prompt(&p.card_id, request_id, false) {
                            Some(msg) => to(serde_json::to_value(&msg)),
                            None => Ok(Value::Null),
                        }
                    }
                    Reply::Prompt { request_id, widget_id, permission } => {
                        self.next_prompt += 1;
                        let ui_id = WIDGET_PROMPT_ID_BASE + self.next_prompt;
                        self.prompts.insert(ui_id, (p.card_id.clone(), request_id));
                        let widget_name =
                            self.broker.manifest(&widget_id).map(|m| m.manifest.name.clone()).unwrap_or_else(|| widget_id.clone());
                        self.host.out.push(WDone::Event(Event::WidgetPermission(WidgetPermissionPrompt {
                            card_id: p.card_id,
                            request_id: ui_id,
                            widget_id,
                            widget_name,
                            permission,
                        })));
                        Ok(Value::Null)
                    }
                }
            }
            Method::WidgetUpdate(p) => {
                if let Some(t) = p.theme {
                    self.host.theme = sanitize_theme(t);
                }
                if let Some(s) = p.settings {
                    if !s.is_object() {
                        return Err(RpcError::new(codes::BAD_PARAMS, "settings debe ser un objeto"));
                    }
                    if let Some(inst) = self.host.instances.get_mut(&p.card_id) {
                        inst.settings = s;
                    }
                }
                Ok(Value::Null)
            }
            Method::WidgetClose(p) => {
                if let Some(pool) = &self.fetch_pool {
                    pool.cancel(&p.card_id);
                }
                self.broker.close_instance(&p.card_id);
                self.host.instances.remove(&p.card_id);
                self.prompts.retain(|_, (c, _)| *c != p.card_id);
                Ok(Value::Null)
            }
            Method::WidgetPermissionResponse(p) => {
                let Some((card, rid)) = self.prompts.get(&p.request_id).cloned().filter(|(c, _)| *c == p.card_id) else {
                    return Err(RpcError::new(codes::NOT_FOUND, "no hay una petición de permiso así para ese widget"));
                };
                self.prompts.remove(&p.request_id);
                let widget_id = self.host.instances.get(&card).map(|i| i.widget.clone());
                if let Some(msg) = self.broker.resolve_prompt(&card, rid, p.granted) {
                    let message = to(serde_json::to_value(&msg))?;
                    self.host.out.push(WDone::Event(Event::WidgetMessage(WidgetPortMessage { card_id: card, message })));
                }
                self.flush_broker_events();
                if p.granted
                    && let Some(w) = widget_id
                {
                    self.persist_grants(&w)?;
                    self.changed();
                }
                Ok(Value::Null)
            }
            Method::WidgetsList(_) => to(serde_json::to_value(self.list_state())),
            Method::WidgetsCard(p) => self.declarative_card(&p.id),
            Method::WidgetsInstall(p) => {
                let path = p.path.ok_or_else(|| RpcError::new(codes::BAD_PARAMS, "falta la ruta"))?;
                let path = sl_core::validate_local_path(&path).map_err(ipc_core_err)?;
                to(serde_json::to_value(self.install(p.source, &path)?))
            }
            Method::WidgetsSetEnabled(p) => self.set_enabled(&p.id, p.enabled).map(|_| Value::Null),
            Method::WidgetsUninstall(p) => self.uninstall(&p.id).map(|_| Value::Null),
            Method::WidgetsSetGrant(p) => self.set_grant(&p.id, &p.permission, p.granted).map(|_| Value::Null),
            Method::WidgetsSetDeveloperMode(p) => {
                self.set_setting(DEV_MODE_KEY, &json!(p.on))?;
                tracing::info!(on = p.on, "modo desarrollador de widgets");
                self.changed();
                Ok(Value::Null)
            }
            other => Err(RpcError::new(codes::UNKNOWN_METHOD, format!("{} no es un método de widgets", other.name()))),
        }
    }

    /// `net.fetch` on the pool: authorized and rate limited here, performed by a pool thread
    /// whose reply arrives later as a `widget.message` event. `None` = not a fetch (or no pool).
    fn try_pooled_fetch(&mut self, card: &str, message: &Value) -> Option<Result<Value, RpcError>> {
        let pool = self.fetch_pool.as_ref()?;
        if message.get("type").and_then(Value::as_str) != Some("call")
            || message.get("method").and_then(Value::as_str) != Some("net.fetch")
        {
            return None;
        }
        let call_id = message.get("id").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok())?;
        let params = message.get("params").cloned();
        Some(match self.broker.begin_fetch(card, call_id, params) {
            Ok(job) => {
                pool.submit(card, job);
                Ok(Value::Null)
            }
            Err(e) => serde_json::to_value(sl_widgets::HostMessage::err(call_id, e))
                .map_err(|e| RpcError::new(codes::INTERNAL, e.to_string())),
        })
    }

    /// `widgets.card`: the declarative card JSON of an installed, enabled `declarative`
    /// package, read through the same resolver that serves `starlight-widget://` (so the same
    /// path rules apply), with package images inlined as `data:` URLs (the UI's CSP only
    /// allows `data:` images). Validated by the UI before rendering.
    fn declarative_card(&self, id: &str) -> Result<Value, RpcError> {
        let not_found = || RpcError::new(codes::NOT_FOUND, "no hay un widget declarativo instalado con ese id");
        let pkg = self.store().widget_packages().get(id).map_err(ipc_core_err)?.filter(|p| p.enabled).ok_or_else(not_found)?;
        let parsed = parse_manifest(&pkg.manifest).map_err(|e| RpcError::new(codes::INTERNAL, e.to_string()))?;
        let card_path = parsed.manifest.card.clone().ok_or_else(not_found)?;
        let res = self.resources.read().unwrap_or_else(|e| e.into_inner());
        let get = |path: &str| {
            let r = res.resolve("GET", &format!("{}://{id}/{path}", sl_widgets::WIDGET_SCHEME));
            (r.status == 200).then_some(r)
        };
        let raw = get(&card_path).ok_or_else(not_found)?;
        if raw.body.len() > MAX_CARD_BYTES {
            return Err(RpcError::new("invalidCard", "la tarjeta declarativa es demasiado grande"));
        }
        let mut card: Value =
            serde_json::from_slice(&raw.body).map_err(|_| RpcError::new("invalidCard", "la tarjeta no es JSON válido"))?;
        inline_images(&mut card, &|path| {
            let r = get(path)?;
            let ok = matches!(r.mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp");
            (ok && r.body.len() <= MAX_CARD_IMAGE_BYTES).then(|| format!("data:{};base64,{}", r.mime, B64.encode(&r.body)))
        }, 0);
        Ok(card)
    }

    pub fn take_out(&mut self) -> Vec<WDone> {
        std::mem::take(&mut self.host.out)
    }
}

/// Largest declarative card file.
const MAX_CARD_BYTES: usize = 512 * 1024;
/// Largest package image inlined into a declarative card (the SDK's `data:` limit).
const MAX_CARD_IMAGE_BYTES: usize = 192 * 1024;

/// Replaces `image.src` package paths with `data:` URLs (`resolve` returns `None` for anything
/// it will not serve; the src is then left as is and the UI shows a placeholder).
fn inline_images(v: &mut Value, resolve: &dyn Fn(&str) -> Option<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str) == Some("image")
                && let Some(src) = o.get("src").and_then(Value::as_str).filter(|s| !s.starts_with("data:")).map(str::to_owned)
                && let Some(data) = resolve(&src)
            {
                o.insert("src".into(), Value::String(data));
            }
            for child in o.values_mut() {
                inline_images(child, resolve, depth + 1);
            }
        }
        Value::Array(a) => {
            for child in a {
                inline_images(child, resolve, depth + 1);
            }
        }
        _ => {}
    }
}

fn warn_unknown_keys(m: &ParsedManifest) {
    let unknown = m.unknown_keys();
    if !unknown.is_empty() {
        tracing::warn!(widget = %m.id(), claves = ?unknown, "claves desconocidas del manifiesto ignoradas");
    }
}

/// Theme tokens (`accent`, `text-muted`... as the SDK writes them to `--sl-<name>`): at most
/// 128, names `[a-z0-9-]{1,64}`, values without control characters (at most 256 bytes).
fn sanitize_theme(t: BTreeMap<String, String>) -> BTreeMap<String, String> {
    t.into_iter()
        .filter(|(k, v)| {
            (1..=64).contains(&k.len())
                && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && v.len() <= 256
                && !v.chars().any(char::is_control)
        })
        .take(128)
        .collect()
}

// ------------------------------------------------------------------ worker thread

enum WJob {
    Call { layer: UiLayer, id: u64, method: Method },
}

/// UI-thread handle to the widget worker.
pub struct WidgetService {
    tx: Option<Sender<WJob>>,
    inbox: Arc<Mutex<VecDeque<WDone>>>,
    thread: Option<JoinHandle<()>>,
    pub resources: Arc<RwLock<WidgetResources>>,
    pub audio: AudioMap,
    hwnd_raw: isize,
    notify: Arc<dyn Fn() + Send + Sync>,
}

impl WidgetService {
    /// Starts the worker. `notify` posts a window message (results are in the inbox).
    pub fn start(
        store: Arc<Mutex<Store>>,
        root: Option<PathBuf>,
        data_dir: Option<PathBuf>,
        rt: tokio::runtime::Handle,
        hwnd_raw: isize,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let resources: Arc<RwLock<WidgetResources>> = Arc::default();
        let audio: AudioMap = Arc::default();
        let (tx, rx) = channel::<WJob>();
        let inbox: Arc<Mutex<VecDeque<WDone>>> = Arc::default();
        // `net.fetch` replies arrive as `widget.message` events for the card's port.
        let deliver: crate::widget_pool::Deliver = {
            let (ib, n) = (inbox.clone(), notify.clone());
            Arc::new(move |card_id, msg| {
                if let Ok(message) = serde_json::to_value(&msg) {
                    ib.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(WDone::Event(Event::WidgetMessage(WidgetPortMessage { card_id, message })));
                    n();
                }
            })
        };
        let net_rt = rt.clone();
        let factory: crate::widget_pool::NetFactory =
            Arc::new(move || Box::new(crate::widget_net::HttpsNet::new(net_rt.clone())) as Box<dyn NetIo + Send>);
        let pool = crate::widget_pool::FetchPool::new(crate::widget_pool::POOL_THREADS, factory, deliver);
        let mut sampler = SystemMetricsSampler::new();
        let deps = CoreDeps {
            store,
            root,
            data_dir,
            resources: resources.clone(),
            net: Box::new(crate::widget_net::HttpsNet::new(rt)),
            audio: audio.clone(),
            geo: Box::new(geolocate),
            system: Box::new(move || sampler.sample()),
            fetch_pool: Some(pool),
        };
        let (ib, n) = (inbox.clone(), notify.clone());
        let thread = std::thread::Builder::new()
            .name("sl-widgets".into())
            .spawn(move || {
                let mut core = WidgetCore::new(deps);
                // Factory widgets, before the first call is served.
                crate::builtin_widgets::seed_at_startup(&mut core);
                worker(core, rx, ib, n)
            })
            .ok();
        Self { tx: Some(tx), inbox, thread, resources, audio, hwnd_raw, notify }
    }

    /// Queues a `widget.*` / `widgets.*` call. `widgets.install` without a path first shows
    /// the native picker (on its own STA thread, owned by the main window).
    pub fn call(&self, layer: UiLayer, id: u64, method: Method) {
        let Some(tx) = self.tx.clone() else { return };
        if let Method::WidgetsInstall(p) = &method
            && p.path.is_none()
        {
            let (source, hwnd, inbox, notify) = (p.source, self.hwnd_raw, self.inbox.clone(), self.notify.clone());
            let notify_tx = tx.clone();
            let spawned = std::thread::Builder::new().name("sl-picker".into()).spawn(move || {
                match crate::picker::pick(hwnd, source == WidgetInstallSource::Folder) {
                    Some(path) => {
                        let m = Method::WidgetsInstall(sl_ipc::WidgetInstallParams {
                            source,
                            path: Some(path.to_string_lossy().into_owned()),
                        });
                        let _ = notify_tx.send(WJob::Call { layer, id, method: m });
                    }
                    None => {
                        inbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(WDone::Reply {
                            layer,
                            id,
                            result: Ok(Value::Null),
                        });
                        notify();
                    }
                }
            });
            if spawned.is_err() {
                tracing::warn!("no se pudo abrir el selector de archivos");
            }
            return;
        }
        if tx.send(WJob::Call { layer, id, method }).is_err() {
            tracing::warn!("el hilo de widgets ya no está");
        }
    }

    pub fn drain(&self) -> Vec<WDone> {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect()
    }

    pub fn shutdown(&mut self) {
        self.tx.take();
        if let Some(t) = self.thread.take()
            && t.join().is_err()
        {
            tracing::warn!("el hilo de widgets terminó con pánico");
        }
    }
}

impl Drop for WidgetService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker(mut core: WidgetCore, rx: Receiver<WJob>, inbox: Arc<Mutex<VecDeque<WDone>>>, notify: Arc<dyn Fn() + Send + Sync>) {
    while let Ok(job) = rx.recv() {
        let WJob::Call { layer, id, method } = job;
        let result = core.handle(method);
        let mut out = core.take_out();
        out.insert(0, WDone::Reply { layer, id, result });
        inbox.lock().unwrap_or_else(|e| e.into_inner()).extend(out);
        notify();
    }
}

// ------------------------------------------------------------------ geolocation

struct ComInitGuard(bool);

impl ComInitGuard {
    fn init_mta() -> windows::core::Result<Self> {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self(true))
    }
}

impl Drop for ComInitGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[derive(Default)]
struct GeoState {
    in_flight: bool,
    last: Option<(std::time::Instant, Result<GeoPosition, WRpcError>)>,
}

const GEO_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(10);
const GEO_ERROR_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(5);
static GEO_STATE: std::sync::OnceLock<Mutex<GeoState>> = std::sync::OnceLock::new();

fn geo_state() -> &'static Mutex<GeoState> {
    GEO_STATE.get_or_init(|| Mutex::new(GeoState::default()))
}

/// `sl.geo.current()` through Windows location services (WinRT `Geolocator`), on a helper
/// MTA thread with a 10 s budget, single-flight guard, RAII `CoUninitialize`, and short
/// cooldown. Only called after the user granted `geolocation`.
fn geolocate() -> Result<GeoPosition, WRpcError> {
    {
        let mut st = geo_state().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, res)) = &st.last {
            let ttl = if res.is_ok() { GEO_CACHE_TTL } else { GEO_ERROR_COOLDOWN };
            if at.elapsed() < ttl {
                return res.clone();
            }
        }
        if st.in_flight {
            return Err(wrpc(ErrorCode::RateLimited, "geolocation request already in progress"));
        }
        st.in_flight = true;
    }

    struct InFlightReset;
    impl Drop for InFlightReset {
        fn drop(&mut self) {
            geo_state().lock().unwrap_or_else(|e| e.into_inner()).in_flight = false;
        }
    }

    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new().name("sl-geo".into()).spawn(move || {
        let _reset = InFlightReset;
        let r = (|| -> windows::core::Result<GeoPosition> {
            let _com = ComInitGuard::init_mta()?;
            let g = windows::Devices::Geolocation::Geolocator::new()?;
            let pos = g.GetGeopositionAsync()?.join()?;
            let c = pos.Coordinate()?;
            let p = c.Point()?.Position()?;
            Ok(GeoPosition { latitude: p.Latitude, longitude: p.Longitude, accuracy_m: c.Accuracy()? })
        })();
        let mapped = match r {
            Ok(p) => Ok(p),
            Err(e) => {
                tracing::info!("ubicación no disponible: {e}");
                Err(wrpc(ErrorCode::Unsupported, "location is not available (Windows location services)"))
            }
        };
        {
            let mut st = geo_state().lock().unwrap_or_else(|e| e.into_inner());
            st.last = Some((std::time::Instant::now(), mapped.clone()));
        }
        let _ = tx.send(mapped);
    });
    if spawned.is_err() {
        geo_state().lock().unwrap_or_else(|e| e.into_inner()).in_flight = false;
        return Err(wrpc(ErrorCode::Internal, "geolocation thread"));
    }
    match rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(res) => res,
        Err(_) => {
            let err = wrpc(ErrorCode::Timeout, "location timed out");
            geo_state().lock().unwrap_or_else(|e| e.into_inner()).last = Some((std::time::Instant::now(), Err(err.clone())));
            Err(err)
        }
    }
}

// ------------------------------------------------------------------ system metrics

#[derive(Debug, Clone, Copy)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

fn filetime_to_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn sample_cpu_times() -> Result<CpuTimes, WRpcError> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
        .map_err(|_| wrpc(ErrorCode::Internal, "GetSystemTimes failed"))?;
    Ok(CpuTimes {
        idle: filetime_to_u64(idle),
        kernel: filetime_to_u64(kernel),
        user: filetime_to_u64(user),
    })
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn read_memory_stats() -> Result<(f64, f64, f64), WRpcError> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut mem) }
        .map_err(|_| wrpc(ErrorCode::Internal, "GlobalMemoryStatusEx failed"))?;

    let total_bytes = mem.ullTotalPhys as f64;
    let avail_bytes = mem.ullAvailPhys as f64;
    let used_bytes = (total_bytes - avail_bytes).max(0.0);
    let ram_total_gb = round1(total_bytes / GIB);
    let ram_used_gb = round1(used_bytes / GIB);
    let ram_percent = if total_bytes > 0.0 {
        round1(((used_bytes / total_bytes) * 100.0).clamp(0.0, 100.0))
    } else {
        round1((mem.dwMemoryLoad as f64).clamp(0.0, 100.0))
    };
    Ok((ram_used_gb, ram_total_gb, ram_percent))
}

/// Real Windows CPU + physical memory telemetry sampler for `system.metrics`.
/// Keeps the previous `GetSystemTimes` sample to compute an accurate delta CPU %
/// and caches snapshots briefly (400 ms) so multiple monitor cards stay consistent.
struct SystemMetricsSampler {
    prev_cpu: Option<CpuTimes>,
    last: Option<(std::time::Instant, SystemMetrics)>,
    cores: u32,
}

impl SystemMetricsSampler {
    fn new() -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
        Self {
            prev_cpu: sample_cpu_times().ok(),
            last: None,
            cores,
        }
    }

    fn sample(&mut self) -> Result<SystemMetrics, WRpcError> {
        const CACHE_TTL: std::time::Duration = std::time::Duration::from_millis(400);
        if let Some((at, cached)) = &self.last
            && at.elapsed() < CACHE_TTL
        {
            return Ok(cached.clone());
        }

        let prev = match self.prev_cpu {
            Some(p) => p,
            None => {
                let p = sample_cpu_times()?;
                std::thread::sleep(std::time::Duration::from_millis(80));
                p
            }
        };
        let mut curr = sample_cpu_times()?;
        let mut d_idle = curr.idle.saturating_sub(prev.idle);
        let mut d_kernel = curr.kernel.saturating_sub(prev.kernel);
        let mut d_user = curr.user.saturating_sub(prev.user);
        let mut d_total = d_kernel.saturating_add(d_user);

        if d_total == 0 {
            std::thread::sleep(std::time::Duration::from_millis(80));
            curr = sample_cpu_times()?;
            d_idle = curr.idle.saturating_sub(prev.idle);
            d_kernel = curr.kernel.saturating_sub(prev.kernel);
            d_user = curr.user.saturating_sub(prev.user);
            d_total = d_kernel.saturating_add(d_user);
        }
        self.prev_cpu = Some(curr);

        // On Windows `kernel` time includes `idle` time.
        let cpu_percent = if d_total > 0 {
            let busy = d_total.saturating_sub(d_idle);
            round1(((busy as f64 / d_total as f64) * 100.0).clamp(0.0, 100.0))
        } else {
            0.0
        };

        let (ram_used_gb, ram_total_gb, ram_percent) = read_memory_stats()?;
        let snapshot = SystemMetrics {
            cpu_percent,
            ram_used_gb,
            ram_total_gb,
            ram_percent,
            cores: self.cores,
        };
        self.last = Some((std::time::Instant::now(), snapshot.clone()));
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests;
