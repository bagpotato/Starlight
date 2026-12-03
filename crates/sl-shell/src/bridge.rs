//! Message bridge (docs/contracts.md §1-3): parses UI messages, dispatches
//! `call`s, replies with `result`s and broadcasts `event`s. Messages only ever
//! come from the two UI webviews (origin is checked in sl-engine).
//!
//! It also connects tiles to the store (`store_host`): history from navigations,
//! downloads, remembered permission decisions and the session snapshot.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use sl_core::{PermissionDecision as CoreDecision, Transition};
use sl_engine::webview2_composition::{InputTarget, Wv2Engine};
use sl_engine::{FindQuery, TileEngine, TileOpts};
use sl_ipc::{
    Event, HostToUi, Method, Nav, NavAction, PermissionDecision, RpcError, RpcResult, SessionRestored, StoreBroadcast,
    StoreMethod, TilePermission, UiLayer, UiToHost, codes,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, HTCAPTION, PostMessageW, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, WM_CLOSE, WM_NCLBUTTONDOWN,
    WM_SYSCOMMAND,
};

use crate::adblock_host::{self, ALLOWLIST_KEY, AdblockPrefs, ENABLED_KEY};
use crate::input::Router;
use crate::store_host::{Done, Job, SessionTile, StoreService, TileOwner};
use sl_engine::webview2_composition::{ClearKinds, ProfileOp};
use crate::widget_host::{AudioEntry, WDone, WidgetService, is_host_setting};
use crate::window;

/// Max messages buffered per layer before it says `ready`.
const MAX_PENDING: usize = 2000;
/// Default duration of the focus-mode animation.
pub const FOCUS_ANIM_MS: u32 = 250;

/// Replies produced asynchronously (find, snapshot) waiting to be sent.
pub type Outbox = Rc<RefCell<Vec<(UiLayer, RpcResult)>>>;

/// What the shell knows about a live tile.
#[derive(Debug, Clone)]
pub struct TileMeta {
    pub owner: TileOwner,
    pub url: String,
    pub title: Option<String>,
    /// Not suspended.
    pub live: bool,
    /// Re-created from the session and not yet adopted by a `tile.create`.
    pub restored: bool,
    /// How the next navigation was started (for the history).
    pub transition: Option<Transition>,
}

pub struct Bridge {
    ready: [bool; 2],
    pending: [VecDeque<String>; 2],
    pub outbox: Outbox,
    pub demo: bool,
    last_seq: u64,
    pub store: Option<StoreService>,
    pub tiles: HashMap<String, TileMeta>,
    /// `tile.permission` waiting for the remembered-decision lookup.
    held_permissions: HashMap<u64, (TilePermission, Option<TileOwner>)>,
    /// `tile.permission` shown to the UI (needed to remember its answer).
    asked_permissions: HashMap<u64, (TilePermission, Option<TileOwner>)>,
    /// download id -> owner of the tile that started it (downloads outlive tiles).
    download_owners: HashMap<String, Option<TileOwner>>,
    focused_tile: Option<String>,
    session_dirty: bool,
    /// Widget platform worker (`widget.*` / `widgets.*`).
    pub widgets: Option<WidgetService>,
    /// Shared ad blocker (`adblock.*`).
    pub blocker: Option<Arc<sl_adblock::Blocker>>,
    /// Layer that opened each widget instance (gallery previews live in the overlay): its
    /// asynchronous `widget.message` events go there.
    widget_layers: HashMap<String, UiLayer>,
    /// Browser import (`import.*`), on its own background threads.
    imports: crate::import_host::ImportHost,
}

/// Where a WebView2 completion sends its follow-up: the store worker (which replies through
/// `Done::Reply`) or, on failure, straight to the outbox.
/// What a picker thread needs to answer (`Send`, unlike [`Followup`]).
struct PickerReply {
    layer: UiLayer,
    id: u64,
}

#[derive(Clone)]
struct Followup {
    tx: Option<std::sync::mpsc::Sender<Job>>,
    outbox: Outbox,
    hwnd: isize,
    layer: UiLayer,
    id: u64,
}

impl Followup {
    fn reply(&self, r: Result<Value, RpcError>) {
        let res = match r {
            Ok(v) => RpcResult::ok(self.id, v),
            Err(e) => RpcResult::err(self.id, e),
        };
        self.outbox.borrow_mut().push((self.layer, res));
        if self.hwnd != 0 {
            crate::app::wake(HWND(self.hwnd as *mut _));
        }
    }

    /// Sends `job` to the store worker (which replies), or replies `fallback` without a store.
    fn store(&self, job: Job, fallback: Result<Value, RpcError>) {
        match &self.tx {
            Some(tx) if tx.send(job).is_ok() => {}
            _ => self.reply(fallback),
        }
    }
}

fn idx(l: UiLayer) -> usize {
    match l {
        UiLayer::Base => 0,
        UiLayer::Overlay => 1,
    }
}

/// What the app must do after a message (things needing the window/router).
pub enum Effect {
    None,
    StartDrag,
}

#[cfg(test)]
fn default_owner() -> TileOwner {
    TileOwner { profile_id: sl_core::DEFAULT_PROFILE_ID.to_owned(), private: false }
}

/// Events also delivered to the overlay layer (everything else goes to base only).
pub fn overlay_receives(e: &Event) -> bool {
    matches!(e, Event::StoreBroadcast(_) | Event::WidgetsChanged(_))
}

/// `tile.permission.kind` as stored in sl-core (`camera`, `otherSensors`, ...).
pub fn permission_kind_key(p: &TilePermission) -> String {
    serde_json::to_value(p.kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "unknown".into())
}

impl Bridge {
    pub fn new(demo: bool, store: Option<StoreService>) -> Self {
        Self {
            ready: [false; 2],
            pending: Default::default(),
            outbox: Rc::default(),
            demo,
            last_seq: 0,
            store,
            tiles: HashMap::new(),
            held_permissions: HashMap::new(),
            asked_permissions: HashMap::new(),
            download_owners: HashMap::new(),
            focused_tile: None,
            session_dirty: false,
            widgets: None,
            blocker: None,
            widget_layers: HashMap::new(),
            imports: Default::default(),
        }
    }

    fn followup(&self, hwnd: HWND, layer: UiLayer, id: u64) -> Followup {
        Followup {
            tx: self.store.as_ref().and_then(StoreService::sender),
            outbox: self.outbox.clone(),
            hwnd: hwnd.0 as isize,
            layer,
            id,
        }
    }

    /// Owner of a live tile. `None` for unknown/destroyed tiles: nothing about
    /// them may be persisted (a late event must never land in the default profile).
    fn owner_of(&self, tile: &str) -> Option<TileOwner> {
        self.tiles.get(tile).map(|m| m.owner.clone())
    }

    fn send(&mut self, engine: &Wv2Engine, layer: UiLayer, msg: &HostToUi) {
        let json = sl_ipc::to_json(msg);
        let i = idx(layer);
        if !self.ready[i] {
            if self.pending[i].len() >= MAX_PENDING {
                self.pending[i].pop_front();
            }
            self.pending[i].push_back(json);
            return;
        }
        if let Err(e) = engine.post_to_ui(layer, &json) {
            tracing::warn!(?layer, "PostWebMessageAsJson falló: {e}");
        }
    }

    pub fn broadcast(&mut self, engine: &Wv2Engine, event: Event) {
        match &event {
            Event::TileTitle(t) => tracing::info!(tile = %t.id, title = %t.title, "evento tile.title"),
            Event::TileLoadState(s) if s.state == sl_ipc::LoadState::Complete => {
                tracing::info!(tile = %s.id, "evento tile.loadState complete")
            }
            Event::TileCrashed(c) => tracing::warn!(tile = %c.id, reason = %c.reason, "evento tile.crashed"),
            Event::ShellKeys(k) => tracing::info!(combo = %k.combo, "evento shell.keys"),
            e => tracing::debug!(name = e.name(), "evento"),
        }
        // Base is the single authority for host events (C4); the overlay only gets
        // the UI's own relay channel (it receives state via `state:sync`).
        let to_overlay = overlay_receives(&event);
        let msg = HostToUi::Event(event);
        self.send(engine, UiLayer::Base, &msg);
        if to_overlay {
            self.send(engine, UiLayer::Overlay, &msg);
        }
    }

    pub fn flush_outbox(&mut self, engine: &Wv2Engine) {
        let items: Vec<_> = self.outbox.borrow_mut().drain(..).collect();
        for (layer, r) in items {
            self.send(engine, layer, &HostToUi::Result(r));
        }
        for (layer, msg) in self.imports.drain() {
            self.send(engine, layer, &msg);
        }
    }

    /// Something in the session changed since the last call.
    pub fn take_session_dirty(&mut self) -> bool {
        std::mem::take(&mut self.session_dirty)
    }

    fn mark_dirty(&mut self) {
        self.session_dirty = true;
    }

    fn store_send(&self, job: Job) {
        if let Some(s) = &self.store {
            s.send(job);
        }
    }

    /// Snapshot input: every live tile with its last URL/title.
    pub fn session_tiles(&self) -> (Vec<SessionTile>, Option<String>) {
        let tiles = self
            .tiles
            .iter()
            .map(|(id, m)| SessionTile {
                id: id.clone(),
                owner: m.owner.clone(),
                url: m.url.clone(),
                title: m.title.clone(),
                live: m.live,
            })
            .collect();
        (tiles, self.focused_tile.clone())
    }

    // ------------------------------------------------------------------ engine -> UI

    /// A contract event from the engine: update what the shell tracks, persist
    /// what must be persisted, and broadcast (permissions may be answered from
    /// the store first).
    pub fn on_event(&mut self, engine: &mut Wv2Engine, event: Event) {
        self.track_audio(&event);
        match &event {
            Event::TileUrl(u) => {
                if let Some(m) = self.tiles.get_mut(&u.id) {
                    m.url = u.url.clone();
                    self.session_dirty = true;
                }
            }
            Event::TileTitle(t) => {
                let owner = self.owner_of(&t.id);
                if let Some(m) = self.tiles.get_mut(&t.id) {
                    m.title = Some(t.title.clone());
                    self.session_dirty = true;
                }
                if owner.is_some_and(|o| !o.private) {
                    self.store_send(Job::Title { tile: t.id.clone(), title: t.title.clone() });
                }
            }
            Event::TileFocusChanged(f) => {
                if f.id.is_some() && f.id != self.focused_tile {
                    self.focused_tile = f.id.clone();
                    self.mark_dirty();
                }
            }
            Event::TilePermission(p) => {
                let owner = self.owner_of(&p.id);
                match owner {
                    Some(o) if self.store.is_some() && !o.private => {
                        self.held_permissions.insert(p.request_id, (p.clone(), Some(o.clone())));
                        self.store_send(Job::PermissionLookup {
                            request_id: p.request_id,
                            owner: o,
                            origin: p.origin.clone(),
                            kind: permission_kind_key(p),
                        });
                        return; // broadcast only if nothing was remembered
                    }
                    owner => {
                        self.asked_permissions.insert(p.request_id, (p.clone(), owner));
                    }
                }
            }
            Event::DownloadProgress(d) => {
                let owner = match self.download_owners.get(&d.id) {
                    Some(o) => o.clone(),
                    None => {
                        let o = d.tile_id.as_deref().and_then(|t| self.owner_of(t));
                        self.download_owners.insert(d.id.clone(), o.clone());
                        o
                    }
                };
                if d.state == sl_ipc::DownloadState::Completed {
                    self.download_owners.remove(&d.id);
                }
                if let Some(owner) = owner.filter(|o| !o.private) {
                    self.store_send(Job::Download { owner, progress: d.clone() });
                }
            }
            _ => {}
        }
        self.broadcast(engine, event);
    }

    /// Keeps the audible-tile list `sl.browser.audio.list` reads (widget worker).
    /// Private tiles are never recorded (and removed if marked private).
    fn track_audio(&self, event: &Event) {
        let Some(w) = &self.widgets else { return };
        let mut map = w.audio.lock().unwrap_or_else(|e| e.into_inner());
        track_audio_into(&self.tiles, &mut map, event);
    }

    /// Results and events of the widget worker.
    pub fn on_widget_done(&mut self, engine: &mut Wv2Engine, done: WDone) {
        match done {
            WDone::Reply { layer, id, result } => {
                let r = match result {
                    Ok(v) => RpcResult::ok(id, v),
                    Err(e) => RpcResult::err(id, e),
                };
                self.send(engine, layer, &HostToUi::Result(r));
            }
            // Asynchronous port messages go to the layer that opened the instance.
            WDone::Event(Event::WidgetMessage(m)) if self.widget_layers.get(&m.card_id) == Some(&UiLayer::Overlay) => {
                self.send(engine, UiLayer::Overlay, &HostToUi::Event(Event::WidgetMessage(m)));
            }
            WDone::Event(e) => self.broadcast(engine, e),
            WDone::Audio { tile, action } => {
                use sl_widgets::rpc::AudioAction as A;
                let r = match action {
                    A::Mute => engine.set_muted(&tile, true),
                    A::Unmute => engine.set_muted(&tile, false),
                    A::Play => engine.media_command(&tile, true),
                    A::Pause => engine.media_command(&tile, false),
                };
                if let Err(e) = r {
                    tracing::debug!(%tile, "control de audio desde un widget: {e}");
                }
            }
        }
    }

    /// `adblock.*` (on the UI thread: the blocker is shared and lock-free to read).
    fn adblock(&mut self, m: Method) -> Result<Value, RpcError> {
        let b = self.blocker.clone().ok_or_else(|| RpcError::new(codes::UNSUPPORTED, "el bloqueador no está disponible"))?;
        match m {
            Method::AdblockGetState(_) => {}
            Method::AdblockSetEnabled(p) => {
                b.set_enabled(p.enabled);
                self.store_send(Job::SetSetting { key: ENABLED_KEY.into(), value: Value::Bool(p.enabled) });
            }
            Method::AdblockAllowSite(p) => {
                if p.site.len() > 2048 || b.allow_site(&p.site).is_none() {
                    return Err(RpcError::new(codes::BAD_PARAMS, "sitio no válido"));
                }
                self.store_send(Job::SetSetting { key: ALLOWLIST_KEY.into(), value: serde_json::json!(b.allowed_sites()) });
            }
            Method::AdblockDisallowSite(p) => {
                b.disallow_site(&p.site);
                self.store_send(Job::SetSetting { key: ALLOWLIST_KEY.into(), value: serde_json::json!(b.allowed_sites()) });
            }
            other => return Err(RpcError::new(codes::UNKNOWN_METHOD, other.name())),
        }
        serde_json::to_value(adblock_host::state(&b)).map_err(|e| RpcError::new(codes::INTERNAL, e.to_string()))
    }

    /// A top-level navigation finished: history entry (never for private tiles).
    pub fn on_navigated(&mut self, id: &str, url: String, title: Option<String>, success: bool) {
        if !success {
            return;
        }
        let (owner, transition) = match self.tiles.get_mut(id) {
            Some(m) => {
                m.url = url.clone();
                (m.owner.clone(), m.transition.take().unwrap_or(Transition::Link))
            }
            None => return, // unknown or already closed tile: never persisted
        };
        self.mark_dirty();
        if owner.private {
            return;
        }
        tracing::debug!(tile = id, %url, "historial");
        self.store_send(Job::Visit { tile: id.to_owned(), owner, url, title, transition, at: sl_core::now_ms() });
    }

    /// Results of the store thread.
    pub fn on_store_done(&mut self, hwnd: HWND, engine: &mut Wv2Engine, done: Done) {
        match done {
            Done::Reply { layer, id, result } => {
                let r = match result {
                    Ok(v) => RpcResult::ok(id, v),
                    Err(e) => RpcResult::err(id, e),
                };
                self.send(engine, layer, &HostToUi::Result(r));
            }
            Done::Permission { request_id, decision } => {
                let Some((p, owner)) = self.held_permissions.remove(&request_id) else { return };
                match decision {
                    Some(d) => {
                        tracing::info!(tile = %p.id, origin = %p.origin, ?d, "permiso respondido con la decisión recordada");
                        if let Err(e) = engine.permission_response(Some(&p.id), request_id, d) {
                            tracing::warn!("respuesta automática de permiso: {e}");
                        }
                    }
                    // Only ask if the request is still pending (its tile may be gone).
                    None if engine.permission_tile(request_id).is_some() => {
                        self.asked_permissions.insert(request_id, (p.clone(), owner));
                        self.broadcast(engine, Event::TilePermission(p));
                    }
                    None => {}
                }
            }
            Done::ExtensionReady { layer, id, profile, folder } => {
                // Step 2 of `extensions.install`: WebView2 loads the copy, then sl-core records it.
                let f = self.followup(hwnd, layer, id);
                let (p, folder2) = (profile.clone(), folder.clone());
                let op = ProfileOp::AddExtension {
                    folder,
                    done: Box::new(move |r| match r {
                        Ok(info) => {
                            tracing::info!(ext = %info.id, name = %info.name, "extensión cargada");
                            let fallback =
                                serde_json::to_value(&info).map_err(|e| RpcError::new(codes::INTERNAL, e.to_string()));
                            f.store(Job::ExtensionRecord { layer, id, profile: p, info, folder: folder2 }, fallback);
                        }
                        Err(e) => {
                            f.store(Job::ExtensionDiscard { folder: folder2 }, Ok(Value::Null));
                            f.reply(Err(e.into()));
                        }
                    }),
                };
                engine.profile_op(Some(&profile), false, op);
            }
            Done::Restore(plan) => {
                let mut restored = Vec::new();
                for (t, owner) in plan.tiles {
                    if self.tiles.contains_key(&t.id) {
                        continue;
                    }
                    let profile_id = (owner.profile_id != sl_core::DEFAULT_PROFILE_ID).then(|| owner.profile_id.clone());
                    let opts = TileOpts { url: t.url.clone(), profile_id, private: false };
                    match engine.create(t.id.clone(), opts) {
                        Ok(()) => {
                            self.tiles.insert(
                                t.id.clone(),
                                TileMeta {
                                    owner,
                                    url: t.url.clone(),
                                    title: t.title.clone(),
                                    live: true,
                                    restored: true,
                                    transition: Some(Transition::Reload),
                                },
                            );
                            restored.push(t);
                        }
                        Err(e) => tracing::warn!(tile = %t.id, "no se pudo restaurar: {e}"),
                    }
                }
                tracing::info!(tarjetas = restored.len(), "sesión restaurada");
                if !restored.is_empty() {
                    self.broadcast(
                        engine,
                        Event::SessionRestored(SessionRestored {
                            profile_id: plan.profile_id,
                            active_space_id: plan.active_space_id,
                            tiles: restored,
                        }),
                    );
                }
            }
        }
    }

    // ------------------------------------------------------------------ UI -> host

    pub fn on_ui_message(
        &mut self,
        hwnd: HWND,
        engine: &mut Wv2Engine,
        router: &mut Router,
        layer: UiLayer,
        json: &str,
    ) -> Effect {
        let msg = match sl_ipc::parse_ui_message(json) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(?layer, "mensaje de UI no válido: {e}");
                return Effect::None;
            }
        };
        match msg {
            UiToHost::Ready(r) => {
                if r.layer != layer {
                    tracing::warn!(?layer, claimed = ?r.layer, "ready con capa incorrecta");
                }
                let i = idx(layer);
                self.ready[i] = true;
                if layer == UiLayer::Base {
                    // A (re)loaded base starts its frame sequence again.
                    self.last_seq = 0;
                }
                let pending: Vec<String> = self.pending[i].drain(..).collect();
                tracing::info!(?layer, pendientes = pending.len(), "UI lista");
                for json in pending {
                    let _ = engine.post_to_ui(layer, &json);
                }
                Effect::None
            }
            UiToHost::HitRegions(h) => {
                if layer == UiLayer::Overlay {
                    match sl_ipc::validate_hit_regions(&h.rects) {
                        Ok(()) => {
                            window::set_overlay_regions(&h.rects);
                            router.set_overlay_regions(h.rects);
                        }
                        Err(e) => tracing::warn!("hitRegions rechazadas: {e}"),
                    }
                } else {
                    tracing::warn!("hitRegions solo se acepta desde el overlay");
                }
                Effect::None
            }
            UiToHost::Frame(f) => {
                if self.demo || layer != UiLayer::Base {
                    return Effect::None; // the demo (or only the base layer) drives the geometry
                }
                if f.seq != 0 && f.seq < self.last_seq {
                    return Effect::None; // stale frame
                }
                self.last_seq = f.seq;
                if let Err(e) = engine.apply_frame(&f.tiles) {
                    tracing::warn!("apply_frame falló: {e}");
                }
                Effect::None
            }
            UiToHost::Call(c) => {
                let (reply, effect) = match Method::parse(&c.method, c.params) {
                    Ok(m) => self.dispatch(hwnd, engine, router, layer, c.id, m),
                    Err(e) => (Some(Err(e)), Effect::None),
                };
                if let Some(r) = reply {
                    let r = match r {
                        Ok(v) => RpcResult::ok(c.id, v),
                        Err(e) => {
                            tracing::debug!(method = %c.method, "error: {e}");
                            RpcResult::err(c.id, e)
                        }
                    };
                    self.send(engine, layer, &HostToUi::Result(r));
                }
                effect
            }
        }
    }

    /// Returns `None` when the reply will be sent later (outbox / store thread).
    fn dispatch(
        &mut self,
        hwnd: HWND,
        engine: &mut Wv2Engine,
        router: &mut Router,
        layer: UiLayer,
        id: u64,
        m: Method,
    ) -> (Option<Result<Value, RpcError>>, Effect) {
        let null = |r: sl_engine::Result<()>| Some(r.map(|_| Value::Null).map_err(RpcError::from));
        let post = |msg: u32, wp: usize| unsafe {
            let _ = PostMessageW(Some(hwnd), msg, WPARAM(wp), LPARAM(0));
        };
        if !matches!(m, Method::Store(_)) && !sl_ipc::call_allowed(layer, &m) {
            tracing::warn!(?layer, method = m.name(), "método no permitido para esta capa");
            return (Some(Err(RpcError::new(codes::FORBIDDEN, "método no permitido para esta capa"))), Effect::None);
        }
        match m {
            Method::TileCreate(p) => {
                if let Some(meta) = self.tiles.get_mut(&p.id)
                    && meta.restored
                {
                    // Re-created from the session at start: adopt it, keep its page.
                    meta.restored = false;
                    return (Some(Ok(Value::Null)), Effect::None);
                }
                let owner = TileOwner {
                    profile_id: p.profile_id.clone().unwrap_or_else(|| sl_core::DEFAULT_PROFILE_ID.to_owned()),
                    private: p.private.unwrap_or(false),
                };
                let url = p.url.clone();
                let r = engine.create(p.id.clone(), TileOpts { url: p.url, profile_id: p.profile_id, private: owner.private });
                if r.is_ok() {
                    self.tiles.insert(
                        p.id,
                        TileMeta { owner, url, title: None, live: true, restored: false, transition: Some(Transition::Typed) },
                    );
                    self.mark_dirty();
                }
                (null(r), Effect::None)
            }
            Method::TileNavigate(p) => {
                let transition = match &p.nav {
                    Nav::Url { .. } => Some(Transition::Typed),
                    Nav::Action(NavAction::Back | NavAction::Forward) => Some(Transition::BackForward),
                    Nav::Action(NavAction::Reload) => Some(Transition::Reload),
                    Nav::Action(NavAction::Stop) => None,
                };
                if let (Some(t), Some(meta)) = (transition, self.tiles.get_mut(&p.id)) {
                    meta.transition = Some(t);
                }
                (null(engine.navigate(&p.id, p.nav)), Effect::None)
            }
            Method::TileDestroy(p) => {
                router.forget_tile(&p.id);
                if let Some(w) = &self.widgets {
                    w.audio.lock().unwrap_or_else(|e| e.into_inner()).remove(&p.id);
                }
                self.asked_permissions.retain(|_, (q, _)| q.id != p.id);
                self.held_permissions.retain(|_, (q, _)| q.id != p.id);
                if self.tiles.remove(&p.id).is_some() {
                    self.mark_dirty();
                }
                self.store_send(Job::TileClosed { tile: p.id.clone() });
                (null(engine.destroy(&p.id)), Effect::None)
            }
            Method::TileFocus(p) => {
                let r = engine.focus(&p.id);
                if r.is_ok() {
                    router.note_focus(InputTarget::Tile(p.id));
                }
                (null(r), Effect::None)
            }
            Method::TileSetMuted(p) => (null(engine.set_muted(&p.id, p.muted)), Effect::None),
            Method::TileMedia(p) => (null(engine.media_command(&p.id, p.play)), Effect::None),
            Method::TileSetZoom(p) => (null(engine.set_zoom(&p.id, p.factor)), Effect::None),
            Method::TileFind(p) => {
                let outbox = self.outbox.clone();
                let wake = hwnd;
                let q = FindQuery { query: p.query, forward: p.forward.unwrap_or(true), match_case: p.match_case.unwrap_or(false) };
                let r = engine.find(
                    &p.id,
                    q,
                    Box::new(move |r| {
                        let res = match r {
                            Ok(f) => RpcResult::ok(id, serde_json::to_value(f).unwrap_or(Value::Null)),
                            Err(e) => RpcResult::err(id, e.into()),
                        };
                        outbox.borrow_mut().push((layer, res));
                        crate::app::wake(wake);
                    }),
                );
                (r.err().map(|e| Err(e.into())), Effect::None)
            }
            Method::TilePrint(p) => (null(engine.print(&p.id)), Effect::None),
            Method::TileDevtools(p) => (null(engine.devtools(&p.id)), Effect::None),
            Method::TileSuspend(p) => {
                if let Some(m) = self.tiles.get_mut(&p.id) {
                    m.live = false;
                    self.session_dirty = true;
                }
                (null(engine.suspend(&p.id)), Effect::None)
            }
            Method::TileResume(p) => {
                if let Some(m) = self.tiles.get_mut(&p.id) {
                    m.live = true;
                    self.session_dirty = true;
                }
                (null(engine.resume(&p.id)), Effect::None)
            }
            Method::TileSnapshot(p) => {
                let outbox = self.outbox.clone();
                let wake = hwnd;
                let r = engine.snapshot(
                    &p.id,
                    Box::new(move |r| {
                        let res = match r {
                            Ok(h) => RpcResult::ok(id, serde_json::json!({ "url": h.url })),
                            Err(e) => RpcResult::err(id, e.into()),
                        };
                        outbox.borrow_mut().push((layer, res));
                        crate::app::wake(wake);
                    }),
                );
                (r.err().map(|e| Err(e.into())), Effect::None)
            }
            Method::TilePermissionResponse(p) => {
                let r = engine.permission_response(Some(&p.id), p.request_id, p.state);
                if r.is_ok() {
                    self.remember_answer(p.request_id, p.state, p.remember.unwrap_or(false));
                }
                (null(r), Effect::None)
            }
            Method::ShellFocusUi(p) => {
                let r = engine.focus_ui(p.layer);
                if r.is_ok() {
                    router.note_focus(InputTarget::Ui(p.layer));
                }
                (null(r), Effect::None)
            }
            Method::ShellSetFocusMode(p) => {
                let ms = p.duration_ms.unwrap_or(FOCUS_ANIM_MS);
                let anim = p.id.map(|id| (id, Duration::from_millis(u64::from(ms))));
                engine.set_focus_mode(p.on, anim);
                (Some(Ok(Value::Null)), Effect::None)
            }
            Method::ShellSetReservedKeys(p) => {
                if p.combos.len() > sl_engine::keys::MAX_CUSTOM_COMBOS {
                    return (Some(Err(RpcError::new(codes::BAD_PARAMS, "demasiadas combinaciones (máx. 32)"))), Effect::None);
                }
                let mut combos = Vec::with_capacity(p.combos.len());
                for c in &p.combos {
                    match sl_engine::keys::parse_combo(c) {
                        Some(k) => combos.push(k),
                        None => {
                            let msg = format!("combinación no válida o no permitida: {c}");
                            return (Some(Err(RpcError::new(codes::BAD_PARAMS, msg))), Effect::None);
                        }
                    }
                }
                engine.set_reserved_keys(combos);
                (Some(Ok(Value::Null)), Effect::None)
            }
            Method::WindowMinimize(_) => {
                post(WM_SYSCOMMAND, SC_MINIMIZE as usize);
                (Some(Ok(Value::Null)), Effect::None)
            }
            Method::WindowMaximize(_) => {
                let sc = if window::is_maximized(hwnd) { SC_RESTORE } else { SC_MAXIMIZE };
                post(WM_SYSCOMMAND, sc as usize);
                (Some(Ok(Value::Null)), Effect::None)
            }
            Method::WindowClose(_) => {
                post(WM_CLOSE, 0);
                (Some(Ok(Value::Null)), Effect::None)
            }
            Method::WindowStartDrag(_) => (Some(Ok(Value::Null)), Effect::StartDrag),
            Method::WindowSetCaptionButtons(p) => {
                if let Some(r) = &p.maximize
                    && let Err(e) = sl_ipc::validate_caption_rect(r)
                {
                    return (Some(Err(RpcError::new(codes::BAD_PARAMS, e.to_string()))), Effect::None);
                }
                window::set_caption_buttons(p.maximize);
                (Some(Ok(Value::Null)), Effect::None)
            }
            Method::Store(m) => (self.dispatch_store(engine, layer, id, m), Effect::None),
            m @ (Method::ExtensionsList(_)
            | Method::ExtensionsInspect(_)
            | Method::ExtensionsInstall(_)
            | Method::ExtensionsSetEnabled(_)
            | Method::ExtensionsRemove(_)
            | Method::ProfilesDelete(_)
            | Method::ProfilesClearData(_)) => {
                let f = self.followup(hwnd, layer, id);
                (self.dispatch_browser(hwnd, engine, router, f, m), Effect::None)
            }
            m @ (Method::WidgetOpen(_)
            | Method::WidgetsCard(_)
            | Method::WidgetMessage(_)
            | Method::WidgetUpdate(_)
            | Method::WidgetClose(_)
            | Method::WidgetPermissionResponse(_)
            | Method::WidgetsList(_)
            | Method::WidgetsInstall(_)
            | Method::WidgetsSetEnabled(_)
            | Method::WidgetsUninstall(_)
            | Method::WidgetsSetGrant(_)
            | Method::WidgetsSetDeveloperMode(_)) => match &self.widgets {
                Some(w) => {
                    match &m {
                        Method::WidgetOpen(p) => {
                            self.widget_layers.insert(p.card_id.clone(), layer);
                        }
                        Method::WidgetClose(p) => {
                            self.widget_layers.remove(&p.card_id);
                        }
                        _ => {}
                    }
                    w.call(layer, id, m);
                    (None, Effect::None)
                }
                None => (Some(Err(RpcError::new(codes::UNSUPPORTED, "la plataforma de widgets no está disponible"))), Effect::None),
            },
            m @ (Method::AdblockGetState(_)
            | Method::AdblockSetEnabled(_)
            | Method::AdblockAllowSite(_)
            | Method::AdblockDisallowSite(_)) => (Some(self.adblock(m)), Effect::None),
            m @ (Method::ImportDetectBrowsers(_) | Method::ImportRun(_) | Method::ImportCancel(_)) => {
                let store = self.store.as_ref().map(StoreService::shared);
                let raw = hwnd.0 as isize;
                let wake = Arc::new(move || {
                    crate::app::wake(HWND(raw as *mut _));
                });
                (self.imports.dispatch(layer, id, m, store, wake), Effect::None)
            }
        }
    }

    /// `extensions.*` and `profiles.*`: WebView2 first (on this thread), then the store worker
    /// records it and replies. Returns `Some` when the reply is immediate.
    fn dispatch_browser(
        &mut self,
        hwnd: HWND,
        engine: &mut Wv2Engine,
        router: &mut Router,
        f: Followup,
        m: Method,
    ) -> Option<Result<Value, RpcError>> {
        let profile_of = |p: &Option<String>| sl_ipc::store::profile_or_default(p).to_owned();
        let needs_store = || RpcError::new(codes::INTERNAL, "la base de datos no está disponible");
        match m {
            Method::ExtensionsList(p) => {
                let profile = profile_of(&p.profile_id);
                let (pid, f2) = (profile.clone(), f.clone());
                let op = ProfileOp::ListExtensions(Box::new(move |r| match r {
                    Ok(live) => {
                        let fallback =
                            serde_json::to_value(&live).map_err(|e| RpcError::new(codes::INTERNAL, e.to_string()));
                        f2.store(Job::ExtensionsMerge { layer: f2.layer, id: f2.id, profile: pid, live }, fallback);
                    }
                    Err(e) => f2.reply(Err(e.into())),
                }));
                engine.profile_op(Some(&profile), false, op);
                None
            }
            Method::ExtensionsInspect(p) => {
                let Some(tx) = f.tx.clone() else { return Some(Err(needs_store())) };
                match p.path {
                    Some(path) => {
                        let _ = tx.send(Job::ExtensionInspect { layer: f.layer, id: f.id, path });
                    }
                    None => {
                        let owner = hwnd.0 as isize;
                        let f = (f.layer, f.id);
                        let f = PickerReply { layer: f.0, id: f.1 };
                        let spawned = std::thread::Builder::new().name("sl-picker".into()).spawn(move || {
                            let title = "Cargar extensión descomprimida (carpeta con manifest.json)";
                            match crate::picker::pick_titled(owner, true, title) {
                                Some(path) => {
                                    let path = path.to_string_lossy().into_owned();
                                    let _ = tx.send(Job::ExtensionInspect { layer: f.layer, id: f.id, path });
                                }
                                None => {
                                    let _ = tx.send(Job::ReplyNull { layer: f.layer, id: f.id });
                                }
                            }
                        });
                        if spawned.is_err() {
                            return Some(Err(RpcError::new(codes::INTERNAL, "no se pudo abrir el selector de carpetas")));
                        }
                    }
                }
                None
            }
            Method::ExtensionsInstall(p) => {
                let Some(tx) = f.tx.clone() else { return Some(Err(needs_store())) };
                let profile = profile_of(&p.profile_id);
                if !sl_core::is_valid_package_id(&profile) {
                    return Some(Err(RpcError::new(codes::BAD_PARAMS, "perfil no válido")));
                }
                let _ = tx.send(Job::ExtensionPrepare { layer: f.layer, id: f.id, profile, path: p.path });
                None
            }
            Method::ExtensionsSetEnabled(p) => {
                let profile = profile_of(&p.profile_id);
                let (pid, ext, enabled, f2) = (profile.clone(), p.id.clone(), p.enabled, f.clone());
                let op = ProfileOp::SetExtensionEnabled {
                    id: p.id,
                    enabled,
                    done: Box::new(move |r| match r {
                        Ok(()) => f2.store(
                            Job::ExtensionSetEnabledRecord { layer: f2.layer, id: f2.id, profile: pid, ext, enabled },
                            Ok(Value::Null),
                        ),
                        Err(e) => f2.reply(Err(e.into())),
                    }),
                };
                engine.profile_op(Some(&profile), false, op);
                None
            }
            Method::ExtensionsRemove(p) => {
                let profile = profile_of(&p.profile_id);
                let (pid, ext, f2) = (profile.clone(), p.id.clone(), f.clone());
                let op = ProfileOp::RemoveExtension {
                    id: p.id,
                    done: Box::new(move |r| match r {
                        // Already gone from WebView2: still forget it and delete the copy.
                        Err(e) if e.code != codes::NOT_FOUND => f2.reply(Err(e.into())),
                        _ => f2.store(
                            Job::ExtensionRemoveRecord { layer: f2.layer, id: f2.id, profile: pid, ext },
                            Ok(Value::Null),
                        ),
                    }),
                };
                engine.profile_op(Some(&profile), false, op);
                None
            }
            Method::ProfilesDelete(p) => {
                if p.id == sl_core::DEFAULT_PROFILE_ID {
                    return Some(Err(RpcError::new("invalidInput", "el perfil predeterminado no se puede borrar")));
                }
                let key = match Wv2Engine::profile_key(Some(&p.id), false) {
                    Ok(k) => k,
                    Err(e) => return Some(Err(e.into())),
                };
                // Its tiles go first (the UI normally closed them already).
                let doomed: Vec<String> =
                    self.tiles.iter().filter(|(_, m)| m.owner.profile_id == p.id).map(|(id, _)| id.clone()).collect();
                if let Some(w) = &self.widgets {
                    w.audio.lock().unwrap_or_else(|e| e.into_inner()).retain(|id, e| e.profile_id != p.id && !doomed.contains(id));
                }
                for id in doomed {
                    router.forget_tile(&id);
                    self.tiles.remove(&id);
                    self.asked_permissions.retain(|_, (q, _)| q.id != id);
                    self.held_permissions.retain(|_, (q, _)| q.id != id);
                    let _ = engine.destroy(&id);
                    self.mark_dirty();
                }
                let (pid, f2) = (p.id.clone(), f.clone());
                let op = ProfileOp::Delete {
                    done: Box::new(move |r| {
                        if let Err(e) = &r {
                            // The folder is still wiped at the next start.
                            tracing::warn!(profile = %pid, "Delete() del perfil de WebView2: {e}");
                        }
                        let job = Job::ProfileDeleteRecord { layer: f2.layer, id: f2.id, profile: pid, wv2_name: key.name };
                        f2.store(job, Ok(Value::Null));
                    }),
                };
                engine.profile_op(Some(&p.id), false, op);
                None
            }
            Method::ProfilesClearData(p) => {
                let range = match p.range() {
                    Ok(r) => r,
                    Err(m) => return Some(Err(RpcError::new(codes::BAD_PARAMS, m))),
                };
                if !p.anything() {
                    return Some(Ok(Value::Null));
                }
                let kinds = ClearKinds {
                    cookies: p.cookies,
                    cache: p.cache,
                    history: p.history,
                    downloads: p.downloads,
                    settings: p.permissions,
                };
                let private = p.private.unwrap_or(false);
                let profile = p.profile_id.clone();
                let f2 = f.clone();
                let op = ProfileOp::ClearData {
                    kinds,
                    range_ms: range,
                    done: Box::new(move |r| match r {
                        Ok(()) => f2.store(Job::ClearProfileData { layer: f2.layer, id: f2.id, params: p }, Ok(Value::Null)),
                        Err(e) => f2.reply(Err(e.into())),
                    }),
                };
                engine.profile_op(profile.as_deref(), private, op);
                None
            }
            other => Some(Err(RpcError::new(codes::UNKNOWN_METHOD, other.name()))),
        }
    }

    /// Persists a remembered `allow`/`deny` for a request the UI answered.
    /// Uses the owner captured when the request arrived (the tile may be gone by
    /// now); never falls back to the default profile, never for private owners.
    fn remember_answer(&mut self, request_id: u64, state: PermissionDecision, remember: bool) {
        let Some((p, owner)) = self.asked_permissions.remove(&request_id) else { return };
        let decision = match state {
            PermissionDecision::Allow => CoreDecision::Allow,
            PermissionDecision::Deny => CoreDecision::Deny,
            PermissionDecision::Default => return,
        };
        if remember && let Some(owner) = owner.filter(|o| !o.private) {
            let kind = permission_kind_key(&p);
            self.store_send(Job::PermissionRemember { owner, origin: p.origin, kind, decision });
        }
    }

    fn dispatch_store(
        &mut self,
        engine: &mut Wv2Engine,
        layer: UiLayer,
        id: u64,
        m: StoreMethod,
    ) -> Option<Result<Value, RpcError>> {
        if !sl_ipc::store::store_method_allowed(layer, m.name()) {
            tracing::warn!(?layer, method = m.name(), "método store.* no permitido para esta capa");
            return Some(Err(RpcError::new(codes::FORBIDDEN, "método no permitido para esta capa")));
        }
        // Host-owned keys (`sl.*`: widget signer pins, grants, developer mode) are only
        // written by the host itself; lifecycle mutations must go through host methods
        // (widgets.*, extensions.*, profiles.delete) so signatures, files and WebView2
        // state stay validated.
        match &m {
            m if is_forbidden_store_mutation(m) => {
                return Some(Err(RpcError::new(
                    codes::FORBIDDEN,
                    "mutación directa de store.* prohibida; usa el método del host correspondiente",
                )));
            }
            StoreMethod::SettingsSetKey(p) if is_host_setting(&p.key) => {
                return Some(Err(RpcError::new(codes::FORBIDDEN, "ajuste reservado del host")));
            }
            StoreMethod::SettingsRemoveKey(p) if is_host_setting(&p.key) => {
                return Some(Err(RpcError::new(codes::FORBIDDEN, "ajuste reservado del host")));
            }
            StoreMethod::SettingsSetKey(p) if p.key == ENABLED_KEY || p.key == ALLOWLIST_KEY => {
                if let Some(b) = &self.blocker {
                    AdblockPrefs::apply_setting(b, &p.key, &p.value);
                }
            }
            _ => {}
        }
        match m {
            StoreMethod::Broadcast(p) => {
                self.broadcast(engine, Event::StoreBroadcast(StoreBroadcast { channel: p.channel, payload: p.payload }));
                Some(Ok(Value::Null))
            }
            StoreMethod::RespondPermission(p) => {
                let request = p.request_id.as_u64().or_else(|| p.request_id.as_str().and_then(|s| s.parse().ok()));
                let state = if p.allow { PermissionDecision::Allow } else { PermissionDecision::Deny };
                // Only live requests are answered (and remembered in the profile of
                // the tile that asked); unknown ids never write anything (C1/C5).
                let Some(rid) = request.filter(|r| self.asked_permissions.contains_key(r)) else {
                    return Some(Err(RpcError::new(codes::NOT_FOUND, "no hay una petición de permiso pendiente con ese id")));
                };
                let tile = self.asked_permissions.get(&rid).map(|(t, _)| t.id.clone());
                let r = engine.permission_response(tile.as_deref(), rid, state);
                if r.is_ok() {
                    self.remember_answer(rid, state, p.remember);
                } else {
                    self.asked_permissions.remove(&rid);
                }
                Some(r.map(|_| Value::Null).map_err(RpcError::from))
            }
            m => self.forward_store(layer, id, m),
        }
    }

    fn forward_store(&self, layer: UiLayer, id: u64, method: StoreMethod) -> Option<Result<Value, RpcError>> {
        match &self.store {
            Some(s) => {
                s.send(Job::Rpc { layer, id, method });
                None
            }
            None => Some(Err(RpcError::new(codes::INTERNAL, "la base de datos no está disponible"))),
        }
    }
}

fn track_audio_into(tiles: &HashMap<String, TileMeta>, map: &mut BTreeMap<String, AudioEntry>, event: &Event) {
    match event {
        Event::TileAudio(a) => {
            let Some(m) = tiles.get(&a.id).filter(|m| !m.owner.private) else {
                map.remove(&a.id);
                return;
            };
            if a.playing || a.muted {
                let title = m.title.clone().unwrap_or_else(|| m.url.clone());
                map.insert(
                    a.id.clone(),
                    AudioEntry {
                        profile_id: m.owner.profile_id.clone(),
                        tile: sl_widgets::rpc::AudioTile {
                            tile_id: a.id.clone(),
                            title,
                            muted: a.muted,
                            playing: a.playing,
                        },
                    },
                );
            } else {
                map.remove(&a.id);
            }
        }
        Event::TileTitle(t) => {
            if tiles.get(&t.id).is_none_or(|m| m.owner.private) {
                map.remove(&t.id);
            } else if let Some(e) = map.get_mut(&t.id) {
                e.tile.title = t.title.clone();
            }
        }
        Event::TileUrl(u) if tiles.get(&u.id).is_none_or(|m| m.owner.private) => {
            map.remove(&u.id);
        }
        _ => {}
    }
}

fn is_forbidden_store_mutation(m: &StoreMethod) -> bool {
    matches!(
        m,
        StoreMethod::WidgetPackagesInstall(_)
            | StoreMethod::WidgetPackagesSetEnabled(_)
            | StoreMethod::WidgetPackagesUninstall(_)
            | StoreMethod::ExtensionsAdd(_)
            | StoreMethod::ExtensionsSetEnabled(_)
            | StoreMethod::ExtensionsRemove(_)
            | StoreMethod::ProfilesDelete(_)
    )
}

/// Enters the system move loop as if the caption had been pressed.
pub fn start_window_drag(hwnd: HWND, engine: &mut Wv2Engine, router: &mut Router) {
    router.cancel_gesture(engine);
    let mut pt = Default::default();
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return;
        }
        let lp = ((pt.y as u32 & 0xFFFF) << 16) | (pt.x as u32 & 0xFFFF);
        let _ = PostMessageW(Some(hwnd), WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(lp as isize));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sl_ipc::PermissionKind;

    #[test]
    fn permission_kinds_match_sl_core_keys() {
        let p = |kind| TilePermission { id: "t".into(), request_id: 1, kind, origin: "https://a".into() };
        assert_eq!(permission_kind_key(&p(PermissionKind::Camera)), "camera");
        assert_eq!(permission_kind_key(&p(PermissionKind::OtherSensors)), "otherSensors");
        assert_eq!(permission_kind_key(&p(PermissionKind::ClipboardRead)), "clipboardRead");
    }

    #[test]
    fn overlay_only_gets_the_relay_channel() {
        use sl_ipc::{ShellKeys, StoreBroadcast, TileTitle};
        assert!(overlay_receives(&Event::StoreBroadcast(StoreBroadcast { channel: "state:sync".into(), payload: Value::Null })));
        assert!(!overlay_receives(&Event::TileTitle(TileTitle { id: "a".into(), title: "t".into() })));
        assert!(!overlay_receives(&Event::ShellKeys(ShellKeys { combo: "Ctrl+K".into() })));
    }

    #[test]
    fn widget_events_reach_the_overlay_only_when_harmless() {
        use sl_ipc::{TileBlockedCount, WidgetsChanged, WidgetsState};
        let changed = Event::WidgetsChanged(WidgetsChanged { state: WidgetsState { developer_mode: false, packages: vec![] } });
        assert!(overlay_receives(&changed), "Settings / gallery live in the overlay");
        assert!(!overlay_receives(&Event::TileBlockedCount(TileBlockedCount { id: "a".into(), count: 1 })));
    }

    #[test]
    fn unknown_tiles_have_no_owner() {
        let b = Bridge::new(false, None);
        assert!(b.owner_of("gone").is_none(), "late events of destroyed tiles are never persisted");
    }

    #[test]
    fn session_tiles_reflect_meta() {
        let mut b = Bridge::new(false, None);
        b.tiles.insert(
            "a".into(),
            TileMeta {
                owner: default_owner(),
                url: "https://a/".into(),
                title: Some("A".into()),
                live: false,
                restored: false,
                transition: None,
            },
        );
        b.focused_tile = Some("a".into());
        let (tiles, focused) = b.session_tiles();
        assert_eq!(focused.as_deref(), Some("a"));
        assert_eq!(tiles.len(), 1);
        assert!(!tiles[0].live);
        assert_eq!(tiles[0].url, "https://a/");
        // A navigation records the transition chosen by tile.navigate, once.
        b.tiles.get_mut("a").unwrap().transition = Some(Transition::Typed);
        b.on_navigated("a", "https://a/next".into(), None, true);
        assert_eq!(b.tiles["a"].url, "https://a/next");
        assert!(b.tiles["a"].transition.is_none());
        assert!(b.take_session_dirty());
        assert!(!b.take_session_dirty());
    }

    #[test]
    fn track_audio_skips_and_purges_private_tiles() {
        use sl_ipc::{TileAudio, TileTitle};
        let mut tiles = HashMap::new();
        tiles.insert(
            "pub".into(),
            TileMeta {
                owner: TileOwner { profile_id: "work".into(), private: false },
                url: "https://music.example".into(),
                title: Some("Song".into()),
                live: true,
                restored: false,
                transition: None,
            },
        );
        tiles.insert(
            "priv".into(),
            TileMeta {
                owner: TileOwner { profile_id: "work".into(), private: true },
                url: "https://secret.example".into(),
                title: Some("Secret".into()),
                live: true,
                restored: false,
                transition: None,
            },
        );
        let mut map = std::collections::BTreeMap::new();
        track_audio_into(&tiles, &mut map, &Event::TileAudio(TileAudio { id: "pub".into(), playing: true, muted: false }));
        track_audio_into(&tiles, &mut map, &Event::TileAudio(TileAudio { id: "priv".into(), playing: true, muted: false }));
        assert_eq!(map.len(), 1);
        assert_eq!(map["pub"].profile_id, "work");
        assert_eq!(map["pub"].tile.title, "Song");
        // Marking a tile private removes it on subsequent events.
        tiles.get_mut("pub").unwrap().owner.private = true;
        track_audio_into(&tiles, &mut map, &Event::TileTitle(TileTitle { id: "pub".into(), title: "New".into() }));
        assert!(map.is_empty());
    }

    #[test]
    fn direct_store_lifecycle_mutations_are_forbidden() {
        use serde_json::json;
        for (name, params) in [
            ("store.widgetPackages.install", json!({"manifest":{"id":"a.b.c","name":"A","version":"1","apiVersion":1,"entry":"i.js"},"installedPath":"C:\\x"})),
            ("store.widgetPackages.setEnabled", json!({"id":"a.b.c","enabled":false})),
            ("store.widgetPackages.uninstall", json!({"id":"a.b.c"})),
            ("store.extensions.add", json!({"id":"e","name":"E","path":"C:\\e"})),
            ("store.extensions.setEnabled", json!({"id":"e","enabled":true})),
            ("store.extensions.remove", json!({"id":"e"})),
            ("store.profiles.delete", json!({"id":"p1"})),
        ] {
            let m = StoreMethod::parse(name, params).unwrap();
            assert!(is_forbidden_store_mutation(&m), "{name}");
        }
        let ok = StoreMethod::parse("store.profiles.list", json!({})).unwrap();
        assert!(!is_forbidden_store_mutation(&ok));
    }
}
