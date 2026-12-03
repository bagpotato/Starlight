//! `sl-core` on a worker thread (PLAN.md §4.4, docs/contracts.md §4).
//!
//! The UI thread never blocks on SQLite: it sends [`Job`]s over a channel to one
//! worker that owns the `Mutex<Store>`; results come back as [`Done`] items in a
//! shared inbox plus a wake-up callback (which posts a window message).
//!
//! Everything that decides *what* is written lives in [`StoreCore::handle`], a plain
//! function over a `Store`, so it is unit-tested without WebView2.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde_json::Value;
use sl_core::{
    DownloadState as CoreDl, NewDownload, NewVisit, PermissionDecision as CoreDecision, SessionCard,
    SessionSnapshot, SessionSpace, Store, Transition,
};
use sl_ipc::store::{UI_STATE_KEY, profile_or_default};
use sl_ipc::{
    BrowserExtensionInfo, ClearBrowsingDataParams, DownloadProgress, DownloadState, PermissionDecision, RestoredTile,
    RpcError, StoreMethod, UiLayer,
};

use crate::extensions_host;

/// `%LOCALAPPDATA%\Starlight` (never the shared temp directory).
pub fn data_dir() -> Option<PathBuf> {
    sl_engine::webview2_composition::env::local_app_data().map(|b| b.join("Starlight"))
}

/// `%LOCALAPPDATA%\Starlight\starlight.db` (override: `STARLIGHT_DB`).
pub fn default_db_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("STARLIGHT_DB") {
        return Some(PathBuf::from(p));
    }
    data_dir().map(|d| d.join("starlight.db"))
}

/// Host-chosen folders under which widget packages / extensions must live.
#[derive(Debug, Clone, Default)]
pub struct Roots {
    pub widgets: Option<PathBuf>,
    pub extensions: Option<PathBuf>,
}

impl Roots {
    pub fn from_data_dir() -> Self {
        let d = data_dir();
        let mk = |name: &str| {
            d.as_ref().map(|d| d.join(name)).filter(|p| std::fs::create_dir_all(p).is_ok())
        };
        Self { widgets: mk("widgets"), extensions: mk("extensions") }
    }
}

/// Whether anything may be persisted for `owner`: not an InPrivate tile and its
/// profile exists and is not private in the database (fails closed).
pub fn persistable(s: &Store, owner: &TileOwner) -> bool {
    !owner.private && matches!(s.profiles().get(&owner.profile_id), Ok(Some(p)) if !p.private)
}

fn as_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Who a tile belongs to (decides whether anything may be persisted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileOwner {
    pub profile_id: String,
    /// InPrivate tile or private profile: nothing is written.
    pub private: bool,
}

/// A live tile as the shell sees it, for the session snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionTile {
    pub id: String,
    pub owner: TileOwner,
    pub url: String,
    pub title: Option<String>,
    pub live: bool,
}

/// Work for the store thread.
#[derive(Debug)]
pub enum Job {
    Rpc { layer: UiLayer, id: u64, method: StoreMethod },
    /// A top-level navigation of a tile completed successfully.
    Visit { tile: String, owner: TileOwner, url: String, title: Option<String>, transition: Transition, at: i64 },
    Title { tile: String, title: String },
    TileClosed { tile: String },
    Download { owner: TileOwner, progress: DownloadProgress },
    PermissionLookup { request_id: u64, owner: TileOwner, origin: String, kind: String },
    PermissionRemember { owner: TileOwner, origin: String, kind: String, decision: CoreDecision },
    SessionSave { tiles: Vec<SessionTile>, focused: Option<String> },
    SessionRestore,
    /// A host-owned setting (e.g. `adblockEnabled`), written without a reply.
    SetSetting { key: String, value: Value },
    /// Reply `null` (a native picker was cancelled).
    ReplyNull { layer: UiLayer, id: u64 },
    /// `extensions.inspect`: validate a folder and read its manifest (file I/O off the UI thread).
    ExtensionInspect { layer: UiLayer, id: u64, path: String },
    /// `extensions.install`, step 1: validate + copy under the extensions root.
    ExtensionPrepare { layer: UiLayer, id: u64, profile: String, path: String },
    /// Step 3 (after WebView2 loaded the copy): record it in sl-core and reply.
    ExtensionRecord { layer: UiLayer, id: u64, profile: String, info: BrowserExtensionInfo, folder: String },
    /// WebView2 refused the copy: delete it.
    ExtensionDiscard { folder: String },
    /// `extensions.list`: what WebView2 reports + the recorded folders.
    ExtensionsMerge { layer: UiLayer, id: u64, profile: String, live: Vec<BrowserExtensionInfo> },
    ExtensionSetEnabledRecord { layer: UiLayer, id: u64, profile: String, ext: String, enabled: bool },
    /// `extensions.remove` (after WebView2 removed it): forget it and delete the copy.
    ExtensionRemoveRecord { layer: UiLayer, id: u64, profile: String, ext: String },
    /// `profiles.delete` (after WebView2 `Delete()`): sl-core cascade, extension copies, and
    /// the WebView2 data folder queued for wiping at the next start.
    ProfileDeleteRecord { layer: UiLayer, id: u64, profile: String, wv2_name: Option<String> },
    /// `profiles.clearData` (after WebView2 `ClearBrowsingData*`): the sl-core part.
    ClearProfileData { layer: UiLayer, id: u64, params: ClearBrowsingDataParams },
}

/// Tiles to re-create at start, with what is needed to create them.
#[derive(Debug, Clone, PartialEq)]
pub struct RestorePlan {
    pub profile_id: Option<String>,
    pub active_space_id: Option<String>,
    pub tiles: Vec<(RestoredTile, TileOwner)>,
}

/// Results for the UI thread.
#[derive(Debug)]
pub enum Done {
    Reply { layer: UiLayer, id: u64, result: Result<Value, RpcError> },
    /// Remembered answer for a pending `tile.permission` (`None` = ask the UI).
    Permission { request_id: u64, decision: Option<PermissionDecision> },
    Restore(RestorePlan),
    /// The extension folder was copied under the root: load it in WebView2 next.
    ExtensionReady { layer: UiLayer, id: u64, profile: String, folder: String },
}

/// The decision logic over a store (runs on the worker thread).
pub struct StoreCore {
    store: Arc<Mutex<Store>>,
    roots: Roots,
    /// tile -> (history entry id, visit start ms) of the page currently shown.
    visits: HashMap<String, (i64, i64)>,
    /// download id -> last persisted state (only downloads not yet finished).
    downloads: HashMap<String, DownloadState>,
    /// Inspected extension manifest bytes + name keyed by canonical folder path.
    inspected_extensions: HashMap<PathBuf, (Vec<u8>, String)>,
}

impl StoreCore {
    /// Wraps an opened store and does the start-up housekeeping: downloads left
    /// `inProgress` by a previous run become `interrupted`, and decisions that were
    /// not remembered are dropped.
    #[cfg(test)]
    pub fn new(store: Arc<Mutex<Store>>) -> Self {
        Self::with_roots(store, Roots::default())
    }

    pub fn with_roots(store: Arc<Mutex<Store>>, roots: Roots) -> Self {
        {
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            match s.downloads().interrupt_stale() {
                Ok(n) if n > 0 => tracing::info!(n, "descargas pendientes marcadas como interrumpidas"),
                Ok(_) => {}
                Err(e) => tracing::warn!("interrupt_stale: {e}"),
            }
            if let Err(e) = s.permissions().clear_session_only() {
                tracing::warn!("clear_session_only: {e}");
            }
        }
        Self { store, roots, visits: HashMap::new(), downloads: HashMap::new(), inspected_extensions: HashMap::new() }
    }

    #[cfg(test)]
    pub fn store(&self) -> &Arc<Mutex<Store>> {
        &self.store
    }

    pub fn handle(&mut self, job: Job) -> Option<Done> {
        let store = self.store.clone();
        let s = store.lock().unwrap_or_else(|e| e.into_inner());
        match job {
            Job::Rpc { layer, id, method } => {
                let name = method.name();
                let result = rpc_with(&s, method, &self.roots);
                if let Err(e) = &result {
                    tracing::debug!(method = name, "store: {e}");
                }
                Some(Done::Reply { layer, id, result })
            }
            Job::Visit { tile, owner, url, title, transition, at } => {
                self.close_visit(&s, &tile, at);
                if !persistable(&s, &owner) || !recordable(&url) {
                    return None;
                }
                let visit = NewVisit { url, title: title.filter(|t| !t.is_empty()), visit_time: at, transition };
                match s.history().add(&owner.profile_id, &visit) {
                    Ok(Some(entry)) => {
                        self.visits.insert(tile, (entry, at));
                    }
                    Ok(None) => {} // private profile
                    Err(e) => tracing::warn!(tile = %tile, "historial: {e}"),
                }
                None
            }
            Job::Title { tile, title } => {
                if let Some((entry, _)) = self.visits.get(&tile)
                    && !title.is_empty()
                    && let Err(e) = s.history().set_title(*entry, &title)
                {
                    tracing::warn!(tile = %tile, "historial (título): {e}");
                }
                None
            }
            Job::TileClosed { tile } => {
                self.close_visit(&s, &tile, sl_core::now_ms());
                None
            }
            Job::Download { owner, progress } => {
                if persistable(&s, &owner) {
                    self.download(&s, &owner.profile_id, progress);
                }
                None
            }
            Job::PermissionLookup { request_id, owner, origin, kind } => {
                let decision = if !persistable(&s, &owner) {
                    None
                } else {
                    match s.permissions().get(&owner.profile_id, &origin, &kind) {
                        Ok(Some(p)) if p.remembered => match p.decision {
                            CoreDecision::Allow => Some(PermissionDecision::Allow),
                            CoreDecision::Deny => Some(PermissionDecision::Deny),
                            CoreDecision::Ask => None,
                        },
                        Ok(_) => None,
                        Err(e) => {
                            tracing::debug!("permisos: {e}");
                            None
                        }
                    }
                };
                Some(Done::Permission { request_id, decision })
            }
            Job::PermissionRemember { owner, origin, kind, decision } => {
                if persistable(&s, &owner)
                    && let Err(e) = s.permissions().set(&owner.profile_id, &origin, &kind, decision, true)
                {
                    tracing::warn!(%origin, %kind, "no se pudo recordar el permiso: {e}");
                }
                None
            }
            Job::SessionSave { tiles, focused } => {
                let tiles: Vec<SessionTile> = tiles.into_iter().filter(|t| persistable(&s, &t.owner)).collect();
                let snapshot = build_snapshot(&s, &tiles, focused.as_deref());
                if let Err(e) = s.session().save(&snapshot) {
                    tracing::warn!("no se pudo guardar la sesión: {e}");
                }
                None
            }
            Job::SessionRestore => Some(Done::Restore(restore_plan(&s))),
            Job::SetSetting { key, value } => {
                if let Err(e) = s.settings().set_json(&key, &value) {
                    tracing::warn!(%key, "no se pudo guardar el ajuste: {e}");
                }
                None
            }
            job => self.handle_browser(&s, job),
        }
    }

    /// Extensions and profile jobs (`extensions.*`, `profiles.*`).
    fn handle_browser(&mut self, s: &Store, job: Job) -> Option<Done> {
        let reply = |layer, id, result| Some(Done::Reply { layer, id, result });
        match job {
            Job::ReplyNull { layer, id } => reply(layer, id, Ok(Value::Null)),
            Job::ExtensionInspect { layer, id, path } => {
                let r = extensions_host::inspect_folder(&path).and_then(|(p, folder)| {
                    if let Ok(canon) = std::fs::canonicalize(&folder.root) {
                        if self.inspected_extensions.len() >= 64 {
                            self.inspected_extensions.clear();
                        }
                        self.inspected_extensions.insert(canon, (folder.manifest_bytes, p.name.clone()));
                    }
                    json(p)
                });
                reply(layer, id, r)
            }
            Job::ExtensionPrepare { layer, id, profile, path } => {
                let r = (|| {
                    let root = self.roots.extensions.as_deref().ok_or_else(|| no_root("extensiones"))?;
                    ensure_profile(s, &profile)?;
                    let (preview, folder) = extensions_host::inspect_folder(&path)?;
                    if let Ok(canon) = std::fs::canonicalize(&folder.root)
                        && let Some((expected_bytes, expected_name)) = self.inspected_extensions.remove(&canon)
                        && (folder.manifest_bytes != expected_bytes || preview.name != expected_name)
                    {
                        return Err(RpcError::new(
                            "invalidExtension",
                            "el manifiesto de la extensión cambió desde la inspección",
                        ));
                    }
                    let dest = extensions_host::copy_into_root(&folder, root, &profile)?;
                    dest.to_str().map(str::to_owned).ok_or_else(|| RpcError::new(sl_ipc::codes::INTERNAL, "ruta no UTF-8"))
                })();
                match r {
                    Ok(folder) => Some(Done::ExtensionReady { layer, id, profile, folder }),
                    Err(e) => reply(layer, id, Err(e)),
                }
            }
            Job::ExtensionRecord { layer, id, profile, mut info, folder } => {
                let r = (|| {
                    let root = self.roots.extensions.as_deref().ok_or_else(|| no_root("extensiones"))?;
                    s.extensions().add_in(&profile, &info.id, &info.name, &folder, root)?;
                    info.path = Some(folder.clone());
                    json(&info)
                })();
                if r.is_err() {
                    tracing::warn!(ext = %info.id, "extensión cargada pero no registrada en sl-core");
                }
                reply(layer, id, r)
            }
            Job::ExtensionDiscard { folder } => {
                if let Some(root) = self.roots.extensions.as_deref()
                    && let Err(e) = extensions_host::remove_copy(&folder, root)
                {
                    tracing::warn!("no se pudo borrar la copia rechazada: {}", e.message);
                }
                None
            }
            Job::ExtensionsMerge { layer, id, profile, mut live } => {
                let recorded = s.extensions().list(&profile).unwrap_or_default();
                for e in &mut live {
                    e.path = recorded.iter().find(|r| r.id == e.id).map(|r| r.path.clone());
                }
                live.sort_by_key(|a| a.name.to_lowercase());
                reply(layer, id, json(live))
            }
            Job::ExtensionSetEnabledRecord { layer, id, profile, ext, enabled } => {
                if let Err(e) = s.extensions().set_enabled(&profile, &ext, enabled)
                    && e.code() != "notFound"
                {
                    tracing::warn!(%ext, "extensión (activar): {e}");
                }
                reply(layer, id, Ok(Value::Null))
            }
            Job::ExtensionRemoveRecord { layer, id, profile, ext } => {
                let path =
                    s.extensions().list(&profile).ok().and_then(|l| l.into_iter().find(|e| e.id == ext)).map(|e| e.path);
                if let (Some(path), Some(root)) = (path, self.roots.extensions.as_deref())
                    && let Err(e) = extensions_host::remove_copy(&path, root)
                {
                    tracing::warn!(%ext, "no se pudo borrar la copia: {}", e.message);
                }
                let r = s.extensions().remove(&profile, &ext).map(|_| Value::Null).map_err(RpcError::from);
                reply(layer, id, r)
            }
            Job::ProfileDeleteRecord { layer, id, profile, wv2_name } => {
                let r = delete_profile_data(s, &self.roots, &profile, wv2_name);
                reply(layer, id, r.map(|_| Value::Null))
            }
            Job::ClearProfileData { layer, id, params } => {
                reply(layer, id, clear_profile_data(s, &params).map(|_| Value::Null))
            }
            other => {
                tracing::warn!(?other, "trabajo del almacén inesperado");
                None
            }
        }
    }

    /// Adds the time spent on the previous page of `tile` to its history entry.
    fn close_visit(&mut self, s: &Store, tile: &str, now: i64) {
        if let Some((entry, started)) = self.visits.remove(tile) {
            let ms = (now - started).max(0);
            if let Err(e) = s.history().add_duration(entry, ms) {
                tracing::debug!(tile, "duración de visita: {e}");
            }
        }
    }

    fn download(&mut self, s: &Store, profile: &str, p: DownloadProgress) {
        let downloads = s.downloads();
        let total = p.total.map(as_i64);
        let received = as_i64(p.received);
        let last = match self.downloads.get(&p.id).copied() {
            Some(l) => Some(l),
            None => match downloads.get(&p.id) {
                Ok(Some(d)) => Some(match d.state {
                    CoreDl::Completed => DownloadState::Completed,
                    CoreDl::InProgress => DownloadState::InProgress,
                    _ => DownloadState::Interrupted,
                }),
                Ok(None) => {
                    let input =
                        NewDownload { id: Some(p.id.clone()), url: p.url.clone(), file: p.file.clone(), mime: None, total };
                    if let Err(e) = downloads.start(profile, input) {
                        tracing::warn!(id = %p.id, "descarga: {e}");
                        return;
                    }
                    Some(DownloadState::InProgress)
                }
                Err(e) => {
                    tracing::warn!(id = %p.id, "descarga: {e}");
                    return;
                }
            },
        };
        let r = match p.state {
            // Resumed after an interruption: sl-core needs the transition first.
            DownloadState::InProgress if last == Some(DownloadState::Interrupted) => downloads
                .transition(&p.id, CoreDl::InProgress, None)
                .and_then(|_| downloads.progress(&p.id, received, total))
                .map(drop),
            DownloadState::InProgress if last == Some(DownloadState::Completed) => Ok(()),
            DownloadState::InProgress => downloads.progress(&p.id, received, total).map(drop),
            DownloadState::Completed if last == Some(DownloadState::Interrupted) => downloads
                .transition(&p.id, CoreDl::InProgress, None)
                .and_then(|_| downloads.progress(&p.id, received, total))
                .and_then(|_| downloads.transition(&p.id, CoreDl::Completed, None))
                .map(drop),
            DownloadState::Completed if last != Some(DownloadState::Completed) => downloads
                .progress(&p.id, received, total)
                .and_then(|_| downloads.transition(&p.id, CoreDl::Completed, None))
                .map(drop),
            DownloadState::Interrupted if last == Some(DownloadState::InProgress) => {
                downloads.transition(&p.id, CoreDl::Interrupted, None).map(drop)
            }
            _ => Ok(()),
        };
        match r {
            Ok(()) if p.state == DownloadState::Completed => {
                // Finished: nothing more to track (bounded map).
                self.downloads.remove(&p.id);
            }
            Ok(()) => {
                self.downloads.insert(p.id, p.state);
            }
            Err(e) => tracing::warn!(id = %p.id, "descarga: {e}"),
        }
    }
}

/// Only real pages go to the history.
fn recordable(url: &str) -> bool {
    let l = url.to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// Live web tiles grouped by the space of their card. Tiles whose card is not in
/// the store, or that are private, are not part of the session.
fn build_snapshot(s: &Store, tiles: &[SessionTile], focused: Option<&str>) -> SessionSnapshot {
    let previous = s.session().load().ok().flatten().unwrap_or_default();
    let extra_of = |id: &str| {
        previous.spaces.iter().flat_map(|sp| sp.cards.iter()).find(|c| c.card_id == id).map(|c| c.extra.clone())
    };
    let mut spaces: Vec<SessionSpace> = Vec::new();
    let mut profile = None;
    let mut active = None;
    for t in tiles.iter().filter(|t| !t.owner.private) {
        let Ok(space_id) = s.cards().space_of(&t.id) else { continue };
        profile.get_or_insert_with(|| t.owner.profile_id.clone());
        if focused == Some(t.id.as_str()) {
            active = Some(space_id.clone());
        }
        let card = SessionCard {
            card_id: t.id.clone(),
            url: Some(t.url.clone()).filter(|u| !u.is_empty()),
            title: t.title.clone(),
            live: t.live,
            extra: extra_of(&t.id).unwrap_or(Value::Null),
        };
        match spaces.iter_mut().find(|sp| sp.space_id == space_id) {
            Some(sp) => sp.cards.push(card),
            None => spaces.push(SessionSpace { space_id, focused_card_id: None, cards: vec![card] }),
        }
    }
    for sp in &mut spaces {
        sp.focused_card_id = focused.filter(|f| sp.cards.iter().any(|c| c.card_id == *f)).map(str::to_owned);
    }
    let active = active
        .or(previous.active_space_id.filter(|a| spaces.iter().any(|sp| &sp.space_id == a)))
        .or_else(|| spaces.first().map(|sp| sp.space_id.clone()));
    SessionSnapshot {
        version: previous.version,
        profile_id: profile.or(previous.profile_id),
        active_space_id: active,
        spaces,
        saved_at: 0,
    }
}

/// Live, non-private web cards of the saved session.
fn restore_plan(s: &Store) -> RestorePlan {
    let snapshot = match s.session().load() {
        Ok(Some(sn)) => sn,
        Ok(None) => return RestorePlan { profile_id: None, active_space_id: None, tiles: vec![] },
        Err(e) => {
            tracing::warn!("no se pudo leer la sesión: {e}");
            return RestorePlan { profile_id: None, active_space_id: None, tiles: vec![] };
        }
    };
    let mut tiles = Vec::new();
    for sp in &snapshot.spaces {
        let Ok(Some(space)) = s.spaces().get(&sp.space_id) else { continue };
        let private = s.profiles().get(&space.profile_id).ok().flatten().is_none_or(|p| p.private);
        if private {
            continue;
        }
        for c in sp.cards.iter().filter(|c| c.live) {
            let Some(url) = c.url.clone().filter(|u| !u.is_empty()) else { continue };
            tiles.push((
                RestoredTile { id: c.card_id.clone(), space_id: sp.space_id.clone(), url, title: c.title.clone() },
                TileOwner { profile_id: space.profile_id.clone(), private: false },
            ));
        }
    }
    RestorePlan { profile_id: snapshot.profile_id, active_space_id: snapshot.active_space_id, tiles }
}

/// The profile exists in sl-core (the UI may have created it in its own state first).
fn ensure_profile(s: &Store, profile: &str) -> Result<(), RpcError> {
    if s.profiles().get(profile)?.is_none() {
        s.profiles().ensure(profile, "Perfil", false)?;
    }
    Ok(())
}

/// Everything Starlight keeps for a deleted profile: sl-core rows (cascade), extension copies
/// and, queued for the next start (when no browser process holds it), its WebView2 folder.
pub fn delete_profile_data(s: &Store, roots: &Roots, profile: &str, wv2_name: Option<String>) -> Result<(), RpcError> {
    if profile == sl_core::DEFAULT_PROFILE_ID {
        return Err(RpcError::new("invalidInput", "el perfil predeterminado no se puede borrar"));
    }
    if let Err(e) = s.profiles().delete(profile)
        && e.code() != "notFound"
    {
        return Err(e.into());
    }
    if let Some(root) = roots.extensions.as_deref()
        && let Err(e) = extensions_host::remove_profile_dir(root, profile)
    {
        tracing::warn!(%profile, "extensiones del perfil: {}", e.message);
    }
    if let Some(name) = wv2_name {
        let mut pending: Vec<String> = s
            .settings()
            .get_json(extensions_host::PENDING_WIPE_KEY)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        if !pending.contains(&name) {
            pending.push(name);
        }
        s.settings().set_json(extensions_host::PENDING_WIPE_KEY, &serde_json::json!(pending))?;
    }
    Ok(())
}

/// The sl-core part of "Borrar datos de navegación" (nothing for private spaces).
pub fn clear_profile_data(s: &Store, p: &ClearBrowsingDataParams) -> Result<(), RpcError> {
    let range = p.range().map_err(|m| RpcError::new(sl_ipc::codes::BAD_PARAMS, m))?;
    if p.private == Some(true) {
        return Ok(());
    }
    let profile = profile_or_default(&p.profile_id);
    if !matches!(s.profiles().get(profile)?, Some(pr) if !pr.private) {
        return Ok(()); // unknown to sl-core (or private): nothing stored
    }
    let (from, to) = range.map_or((None, None), |(a, b)| (Some(a), Some(b)));
    if p.history {
        s.history().delete_range(profile, from, to)?;
    }
    if p.downloads {
        s.downloads().clear(profile, from, to)?;
    }
    if p.permissions {
        s.permissions().clear(profile)?;
    }
    Ok(())
}

/// Wipes the WebView2 data folders queued by [`delete_profile_data`]. Call at start, before
/// the WebView2 environment exists.
pub fn sweep_profile_wipes(s: &Store, udf: &std::path::Path) {
    let pending: Vec<String> = s
        .settings()
        .get_json(extensions_host::PENDING_WIPE_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    if pending.is_empty() {
        return;
    }
    let left = extensions_host::wipe_profile_dirs(udf, &pending);
    let r = if left.is_empty() {
        s.settings().remove(extensions_host::PENDING_WIPE_KEY)
    } else {
        s.settings().set_json(extensions_host::PENDING_WIPE_KEY, &serde_json::json!(left))
    };
    if let Err(e) = r {
        tracing::warn!("perfiles pendientes de borrar: {e}");
    }
}

fn json<T: serde::Serialize>(v: T) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(|e| {
        tracing::warn!("serialización de una respuesta del almacén: {e}");
        RpcError::new(sl_ipc::codes::INTERNAL, "error interno del almacén")
    })
}

fn count(n: usize) -> Result<Value, RpcError> {
    json(u32::try_from(n).unwrap_or(u32::MAX))
}

fn no_root(what: &str) -> RpcError {
    RpcError::new(sl_ipc::codes::UNSUPPORTED, format!("no hay carpeta de {what} disponible"))
}


/// Executes one `store.*` method. `store.broadcast` and `store.respondPermission`
/// are handled by the bridge (the latter needs the live request to know the
/// tile's real profile), so they never write here.
pub fn rpc_with(s: &Store, m: StoreMethod, roots: &Roots) -> Result<Value, RpcError> {
    use StoreMethod as M;
    let null = |r: sl_core::Result<()>| r.map(|_| Value::Null).map_err(RpcError::from);
    match m {
        M::ProfilesList(_) => json(s.profiles().list()?),
        M::ProfilesCreate(p) => json(s.profiles().create(&p.name, p.private.unwrap_or(false))?),
        M::ProfilesRename(p) => null(s.profiles().rename(&p.id, &p.name)),
        M::ProfilesDelete(p) => null(s.profiles().delete(&p.id)),

        M::SpacesList(p) => json(s.spaces().list(profile_or_default(&p.profile_id))?),
        M::SpacesGet(p) => json(s.spaces().get(&p.id)?),
        M::SpacesCreate(p) => json(s.spaces().create(profile_or_default(&p.profile_id), p.space)?),
        M::SpacesUpdate(p) => json(s.spaces().update(&p.id, p.update)?),
        M::SpacesReorder(p) => null(s.spaces().reorder(profile_or_default(&p.profile_id), &p.ids)),
        M::SpacesDelete(p) => null(s.spaces().delete(&p.id)),

        M::CardsList(p) => json(s.cards().list(&p.space_id)?),
        M::CardsGet(p) => json(s.cards().get(&p.id)?),
        M::CardsInsert(p) => null(s.cards().insert(&p.space_id, &p.card)),
        M::CardsUpdate(p) => null(s.cards().update(&p.card)),
        M::CardsMoveToSpace(p) => null(s.cards().move_to_space(&p.id, &p.space_id)),
        M::CardsDelete(p) => null(s.cards().delete(&p.id)),

        M::LayoutsGet(p) => json(s.layouts().get(&p.space_id, p.breakpoint)?),
        M::LayoutsAll(p) => json(s.layouts().all(&p.space_id)?),
        M::LayoutsSave(p) => json(s.layouts().save(&p.space_id, p.breakpoint, &p.items)?),
        M::LayoutsSaveIfVersion(p) => {
            json(s.layouts().save_if_version(&p.space_id, p.breakpoint, &p.items, p.expected_version)?)
        }
        M::LayoutsDelete(p) => null(s.layouts().delete(&p.space_id, p.breakpoint)),

        M::HistorySearch(p) => json(s.history().query(profile_or_default(&p.profile_id), &p.query)?),
        M::HistoryHeatmap(p) => json(s.history().heatmap(profile_or_default(&p.profile_id), &p.query)?),
        M::HistorySiteActivity(p) => {
            json(s.history().site_activity(profile_or_default(&p.profile_id), p.from, p.to, p.limit.unwrap_or(50))?)
        }
        M::HistoryDeleteRange(p) => count(s.history().delete_range(profile_or_default(&p.profile_id), p.from, p.to)?),
        M::HistoryDeleteUrl(p) => count(s.history().delete_url(profile_or_default(&p.profile_id), &p.url)?),
        M::HistoryDelete(p) => null(s.history().delete(p.id)),

        M::BookmarksTree(p) => json(s.bookmarks().tree(profile_or_default(&p.profile_id))?),
        M::BookmarksChildren(p) => {
            json(s.bookmarks().children(profile_or_default(&p.profile_id), p.parent_id.as_deref())?)
        }
        M::BookmarksSearch(p) => {
            json(s.bookmarks().search(profile_or_default(&p.profile_id), &p.text, p.limit.unwrap_or(50))?)
        }
        M::BookmarksCreateFolder(p) => json(s.bookmarks().create_folder(
            profile_or_default(&p.profile_id),
            p.parent_id.as_deref(),
            &p.title,
            p.position,
        )?),
        M::BookmarksCreateBookmark(p) => {
            let url = p
                .url
                .as_deref()
                .ok_or_else(|| RpcError::new(sl_ipc::codes::BAD_PARAMS, "createBookmark necesita `url`"))?;
            json(s.bookmarks().create_bookmark(
                profile_or_default(&p.profile_id),
                p.parent_id.as_deref(),
                &p.title,
                url,
                p.position,
            )?)
        }
        M::BookmarksUpdate(p) => null(s.bookmarks().update(&p.id, &p.title, p.url.as_deref())),
        M::BookmarksMove(p) => null(s.bookmarks().move_to(&p.id, p.parent_id.as_deref(), p.position)),
        M::BookmarksDelete(p) => null(s.bookmarks().delete(&p.id)),
        M::BookmarksImport(p) => {
            count(s.bookmarks().import(profile_or_default(&p.profile_id), p.parent_id.as_deref(), &p.items)?)
        }

        M::DownloadsList(p) => json(s.downloads().list(profile_or_default(&p.profile_id))?),
        M::DownloadsRemove(p) => null(s.downloads().remove(&p.id)),
        M::DownloadsClearFinished(p) => count(s.downloads().clear_finished(profile_or_default(&p.profile_id))?),

        M::PermissionsList(p) => json(s.permissions().list(profile_or_default(&p.profile_id))?),
        M::PermissionsListOrigin(p) => {
            json(s.permissions().list_origin(profile_or_default(&p.profile_id), &p.origin)?)
        }
        M::PermissionsSet(p) => json(s.permissions().set(
            profile_or_default(&p.profile_id),
            &p.origin,
            &p.kind,
            p.decision,
            p.remembered.unwrap_or(true),
        )?),
        M::PermissionsRemove(p) => null(s.permissions().remove(profile_or_default(&p.profile_id), &p.origin, &p.kind)),
        M::PermissionsClearOrigin(p) => {
            count(s.permissions().clear_origin(profile_or_default(&p.profile_id), &p.origin)?)
        }

        M::WidgetPackagesList(_) => json(s.widget_packages().list()?),
        M::WidgetPackagesGet(p) => json(s.widget_packages().get(&p.id)?),
        M::WidgetPackagesInstall(p) => {
            let root = roots.widgets.as_deref().ok_or_else(|| no_root("widgets"))?;
            json(s.widget_packages().install_in(&p.manifest, &p.installed_path, root)?)
        }
        M::WidgetPackagesSetEnabled(p) => null(s.widget_packages().set_enabled(&p.id, p.enabled)),
        M::WidgetPackagesUninstall(p) => null(s.widget_packages().uninstall(&p.id)),

        M::WidgetStateGet(p) => json(s.widget_state().get(&p.instance_id, &p.key)?),
        M::WidgetStateSet(p) => null(s.widget_state().set(&p.instance_id, &p.key, &p.value)),
        M::WidgetStateDelete(p) => null(s.widget_state().delete(&p.instance_id, &p.key)),
        M::WidgetStateAll(p) => json(s.widget_state().all(&p.instance_id)?),
        M::WidgetStateClear(p) => count(s.widget_state().clear(&p.instance_id)?),

        M::ExtensionsList(p) => json(s.extensions().list(profile_or_default(&p.profile_id))?),
        M::ExtensionsAdd(p) => {
            let root = roots.extensions.as_deref().ok_or_else(|| no_root("extensiones"))?;
            null(s.extensions().add_in(profile_or_default(&p.profile_id), &p.id, &p.name, &p.path, root))
        }
        M::ExtensionsSetEnabled(p) => {
            null(s.extensions().set_enabled(profile_or_default(&p.profile_id), &p.id, p.enabled))
        }
        M::ExtensionsRemove(p) => null(s.extensions().remove(profile_or_default(&p.profile_id), &p.id)),

        M::SettingsGet(_) => json(s.settings().get()?),
        M::SettingsSet(p) => null(s.settings().set(&p.settings)),
        M::SettingsUpdate(p) => json(s.settings().update(&p.patch)?),
        M::SettingsGetKey(p) => json(s.settings().get_json(&p.key)?),
        M::SettingsSetKey(p) => {
            let value = if p.key == UI_STATE_KEY { compat::strip_private(s, p.value) } else { p.value };
            null(s.settings().set_json(&p.key, &value))
        }
        M::SettingsRemoveKey(p) => null(s.settings().remove(&p.key)),

        M::SessionLoad(_) => json(s.session().load()?),
        M::SessionSave(p) => json(s.session().save(&p.snapshot)?),
        M::SessionClear(_) => null(s.session().clear()),

        M::TransferExport(p) => json(s.transfer().export(profile_or_default(&p.profile_id), p.space_ids.as_deref())?),
        M::TransferImport(p) => json(s.transfer().import(
            profile_or_default(&p.profile_id),
            &p.bundle,
            &p.options.unwrap_or_default(),
        )?),

        M::LoadState(_) => json(s.settings().get_json(UI_STATE_KEY)?),
        // Private spaces never reach the disk, whatever the UI sends (defence in depth).
        M::SaveState(p) => null(s.settings().set_json(UI_STATE_KEY, &compat::strip_private(s, p.state))),
        M::ExportBundleCompat(_) => json(compat::export_bundle(s)?),
        M::ImportBundleCompat(p) => json(compat::import_bundle(s, &p.bundle)?),
        M::GetActivityHeatmap(p) => {
            let q = sl_core::HeatmapQuery { tz_offset_minutes: p.tz_offset_minutes.unwrap_or(0), ..Default::default() };
            json(s.history().heatmap(sl_core::DEFAULT_PROFILE_ID, &q)?)
        }
        // Never persisted blindly into the default profile (audit C1): only the
        // bridge, which knows the live request's tile and profile, answers it.
        M::RespondPermission(_) => {
            Err(RpcError::new(sl_ipc::codes::NOT_FOUND, "no hay una petición de permiso pendiente con ese id"))
        }
        M::Broadcast(_) => Ok(Value::Null),
    }
}

/// UI-thread handle to the worker.
pub struct StoreService {
    store: Arc<Mutex<Store>>,
    tx: Option<Sender<Job>>,
    inbox: Arc<Mutex<VecDeque<Done>>>,
    thread: Option<JoinHandle<()>>,
}

impl StoreService {
    /// Opens the database and starts the worker. `notify` is called (from the worker
    /// thread) after each [`Done`] is queued.
    pub fn start(store: Store, notify: Box<dyn Fn() + Send>) -> Self {
        let store = Arc::new(Mutex::new(store));
        let store_for_handle = store.clone();
        let (tx, rx) = channel::<Job>();
        let inbox: Arc<Mutex<VecDeque<Done>>> = Arc::default();
        let core = StoreCore::with_roots(store.clone(), Roots::from_data_dir());
        let ib = inbox.clone();
        let thread = std::thread::Builder::new()
            .name("sl-store".into())
            .spawn(move || worker(core, rx, ib, notify))
            .ok();
        Self { store: store_for_handle, tx: Some(tx), inbox, thread }
    }

    /// The store itself, for other workers (the widget host). Never lock it on the UI thread.
    pub fn shared(&self) -> Arc<Mutex<Store>> {
        self.store.clone()
    }

    /// A sender for completions that run outside the bridge (WebView2 callbacks).
    pub fn sender(&self) -> Option<Sender<Job>> {
        self.tx.clone()
    }

    pub fn send(&self, job: Job) {
        if let Some(tx) = &self.tx
            && tx.send(job).is_err()
        {
            tracing::warn!("el hilo del almacén ya no está");
        }
    }

    pub fn drain(&self) -> Vec<Done> {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect()
    }

    /// Finishes queued work (e.g. the final session save) and joins the worker.
    pub fn shutdown(&mut self) {
        self.tx.take();
        if let Some(t) = self.thread.take()
            && t.join().is_err()
        {
            tracing::warn!("el hilo del almacén terminó con pánico");
        }
    }
}

impl Drop for StoreService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker(mut core: StoreCore, rx: Receiver<Job>, inbox: Arc<Mutex<VecDeque<Done>>>, notify: Box<dyn Fn() + Send>) {
    while let Ok(job) = rx.recv() {
        if let Some(done) = core.handle(job) {
            inbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(done);
            notify();
        }
    }
}

#[cfg(test)]
mod tests;

mod compat;
