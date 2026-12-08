//! `TileEngine` over WebKitGTK 6 + GTK 4 (Linux).
//!
//! | Module         | Role                                                          |
//! |----------------|---------------------------------------------------------------|
//! | `layers`       | widget tree (base UI / tiles / overlay UI) and input pass-through |
//! | `ui_view`      | the two UI webviews, `window.chrome.webview` IPC shim         |
//! | `schemes`      | `starlight://` and `starlight-widget://` (UI context only)    |
//! | `tile`         | one web card: rounded clip, placement, resize, focus animation |
//! | `tile_events`  | WebKit signals -> contract events                              |
//! | `profiles`     | profiles as WebKit network sessions (private = ephemeral)     |
//! | `downloads`    | downloads to the XDG Downloads folder                         |
//! | `keymap`       | GDK keys -> VK codes for the shared shortcut logic             |
//!
//! Isolation: the UI webviews live in their own `WebContext` (the only one with the
//! custom schemes) and network session; tiles use the default context and one
//! session per profile.

mod downloads;
mod keymap;
pub mod layers;
mod profiles;
mod schemes;
mod tile;
mod tile_events;
mod ui_view;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use sl_ipc::{
    ContextMenuKind, Event, FindResult, PermissionDecision, PermissionKind, ShellKeys, TileContextMenu,
    TilePermission, TileUrl, UiLayer, codes,
};
use webkit6::prelude::*;
use webkit6::glib::translate::IntoGlib;
use webkit6::{gdk, glib};

pub use layers::set_overlay_regions;

use crate::host::{BLOCKED_COUNT_INTERVAL, HostEngine, HostNotice, ProfileOp, profile_key};
use crate::keys::{Mods, reserved_combo};
use crate::policy::valid_url;
use crate::resources::Resources;
use crate::{
    Completion, EngineError, FindQuery, InputEvent, Nav, NavAction, Result, Size, SnapshotHandle, TileEngine,
    TileGeometry, TileId, TileOpts,
};
use tile::Tile;
use tile_events::TileCtx;
use ui_view::UiView;

/// Max size of a favicon PNG.
pub(crate) const MAX_FAVICON: u64 = 1024 * 1024;
/// Max matches counted by find-in-page.
const MAX_FIND_MATCHES: u32 = 1000;
/// A requested focus animation that never got a moving frame is dropped after this.
const FOCUS_ANIM_STALE: Duration = Duration::from_secs(1);

/// Work produced by WebKit signal handlers, processed in [`GtkEngine::pump`].
pub(crate) enum Internal {
    Notice(HostNotice),
    /// Produced by a tile's handlers, tagged with the tile generation; dropped
    /// (permissions: denied) if that tile no longer exists.
    FromTile { id: TileId, generation: u64, item: Box<Internal> },
    ContextMenu {
        id: TileId,
        local: (f64, f64),
        kind: ContextMenuKind,
        link: Option<String>,
        src: Option<String>,
        selection: Option<String>,
    },
    Snapshot { key: String, png: Vec<u8>, done: Completion<SnapshotHandle> },
    Favicon { id: TileId, png: Vec<u8> },
    Permission { id: TileId, request: webkit6::PermissionRequest, kind: PermissionKind, origin: String },
    /// Inject the pending cosmetic CSS into the tile's current document.
    Cosmetic { id: TileId },
    /// The ad blocker's count of a tile changed.
    Blocked { id: TileId },
    FindDone { id: TileId, matches: i32 },
    /// The UI's CSS px -> GTK px factor changed: re-place every tile.
    CssScaleChanged,
}

/// State shared with signal handlers (never borrowed across a WebKit call).
pub(crate) struct Shared {
    queue: RefCell<VecDeque<Internal>>,
    wake: Box<dyn Fn() -> bool>,
    wake_pending: Cell<bool>,
    focus_mode: Cell<bool>,
    custom_keys: RefCell<Vec<crate::keys::Combo>>,
    pub(crate) next_download: Cell<u64>,
    /// Milliseconds since the epoch at engine start (unique download ids).
    pub(crate) run_id: u128,
    pub(crate) resources: Resources,
    pub(crate) blocker: Option<Arc<sl_adblock::Blocker>>,
    pub(crate) widgets: Option<Arc<RwLock<sl_widgets::WidgetResources>>>,
    /// Random per run: authenticates UI -> host messages (see `ui_view`).
    pub(crate) token: String,
    /// `WebView::page_id` -> tile id (downloads find their tile through it).
    views: RefCell<HashMap<u64, TileId>>,
    /// Cosmetic CSS of each tile's current page.
    pending_css: RefCell<HashMap<TileId, String>>,
}

impl Shared {
    pub(crate) fn push(&self, item: Internal) {
        self.queue.borrow_mut().push_back(item);
        if !self.wake_pending.replace(true) && !(self.wake)() {
            self.wake_pending.set(false);
        }
    }

    pub(crate) fn emit(&self, e: Event) {
        self.push(Internal::Notice(HostNotice::Event(e)));
    }

    pub(crate) fn tile_of_view(&self, view: &webkit6::WebView) -> Option<TileId> {
        self.views.borrow().get(&view.page_id()).cloned()
    }

    /// A top-level navigation started: new page, new stats, new cosmetic CSS.
    pub(crate) fn adblock_navigation_starting(&self, id: &str, url: &str) {
        let Some(b) = &self.blocker else { return };
        b.stats().reset_tile(id);
        self.push(Internal::Blocked { id: id.to_owned() });
        match b.style_sheet_for(url) {
            Some(css) => self.pending_css.borrow_mut().insert(id.to_owned(), css),
            None => self.pending_css.borrow_mut().remove(id),
        };
    }

    /// The committed URL changed without a load (same-document navigation).
    pub(crate) fn adblock_source_changed(&self, id: &str, url: &str) {
        if let Some(b) = &self.blocker
            && !self.pending_css.borrow().contains_key(id)
            && let Some(css) = b.style_sheet_for(url)
        {
            self.pending_css.borrow_mut().insert(id.to_owned(), css);
        }
    }
}

pub struct EngineConfig {
    /// Load the UI from the Vite dev server (`STARLIGHT_DEV=1`).
    pub dev: bool,
    /// Called (at most once per pump) when handlers queued work; must schedule
    /// [`HostEngine::pump`] on the UI thread. Returns whether it was scheduled.
    pub wake: Box<dyn Fn() -> bool>,
    pub blocker: Option<Arc<sl_adblock::Blocker>>,
    pub widgets: Option<Arc<RwLock<sl_widgets::WidgetResources>>>,
    /// Per-user data folder (web profiles go to `<data>/web`).
    pub data_dir: Option<PathBuf>,
}

struct PendingPermission {
    tile: TileId,
    request: webkit6::PermissionRequest,
}

pub struct GtkEngine {
    shared: Rc<Shared>,
    dev: bool,
    root: gtk::Overlay,
    layer: layers::TileLayer,
    styles: layers::TileStyles,
    ui_ctx: webkit6::WebContext,
    ui_session: webkit6::NetworkSession,
    tile_ctx: webkit6::WebContext,
    profiles: Profiles,
    ui: Vec<UiView>,
    tiles: HashMap<TileId, Tile>,
    /// Bottom -> top ids of the visible tiles.
    stack: Vec<TileId>,
    next_generation: u64,
    next_serial: u64,
    next_request: u64,
    permissions: HashMap<u64, PendingPermission>,
    warned_unknown: HashSet<TileId>,
    focus_anim: Option<(TileId, Duration, Instant)>,
    blocked_dirty: HashSet<TileId>,
    blocked_last_emit: Option<Instant>,
    finds: HashMap<TileId, Completion<FindResult>>,
    find_terms: HashMap<TileId, (String, bool)>,
    /// The last frame as the UI sent it (CSS px), re-applied when the scale changes.
    last_frame: Vec<TileGeometry>,
    shut_down: bool,
}

use profiles::Profiles;

impl GtkEngine {
    /// Builds the engine and its widget tree (GTK must be initialized).
    pub fn new(cfg: EngineConfig) -> Result<Self> {
        let shared = Rc::new(Shared {
            queue: RefCell::new(VecDeque::new()),
            wake: cfg.wake,
            wake_pending: Cell::new(false),
            focus_mode: Cell::new(false),
            custom_keys: RefCell::new(Vec::new()),
            next_download: Cell::new(0),
            run_id: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis()),
            resources: Resources::new(cfg.dev),
            blocker: cfg.blocker,
            widgets: cfg.widgets,
            token: glib::uuid_string_random().replace('-', ""),
            views: RefCell::new(HashMap::new()),
            pending_css: RefCell::new(HashMap::new()),
        });
        tracing::info!(
            "WebKitGTK {}.{}.{}",
            webkit6::functions::major_version(),
            webkit6::functions::minor_version(),
            webkit6::functions::micro_version()
        );

        let (root, layer) = layers::build_root();
        let ui_ctx = webkit6::WebContext::new();
        schemes::install(&ui_ctx, &shared);
        let tile_ctx = webkit6::WebContext::default().unwrap_or_default();
        let profiles = Profiles::new(cfg.data_dir.as_deref());
        let ui_session = profiles.ui_session();

        let engine = Self {
            shared,
            dev: cfg.dev,
            root,
            layer,
            styles: layers::TileStyles::new(),
            ui_ctx,
            ui_session,
            tile_ctx,
            profiles,
            ui: Vec::new(),
            tiles: HashMap::new(),
            stack: Vec::new(),
            next_generation: 0,
            next_serial: 0,
            next_request: 0,
            permissions: HashMap::new(),
            warned_unknown: HashSet::new(),
            focus_anim: None,
            blocked_dirty: HashSet::new(),
            blocked_last_emit: None,
            finds: HashMap::new(),
            find_terms: HashMap::new(),
            last_frame: Vec::new(),
            shut_down: false,
        };
        engine.install_shortcuts();
        Ok(engine)
    }

    /// The widget the shell puts in the window.
    pub fn widget(&self) -> &gtk::Overlay {
        &self.root
    }

    pub fn has_ui_dist(&self) -> bool {
        self.shared.resources.has_ui_dist()
    }

    /// Reserved shortcuts (`shell.keys`): captured before the focused *tile* sees
    /// them. The UI webviews handle their own keys.
    fn install_shortcuts(&self) {
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let s = Rc::downgrade(&self.shared);
        key.connect_key_pressed(move |ctl, keyval, keycode, state| {
            let Some(s) = s.upgrade() else { return glib::Propagation::Proceed };
            let widget = ctl.widget();
            let focus = widget.as_ref().and_then(|w| w.root()).and_then(|r| r.focus());
            let in_ui = focus
                .and_then(|f| f.ancestor(webkit6::WebView::static_type()))
                .is_some_and(|w| w.has_css_class("sl-ui"));
            if in_ui {
                return glib::Propagation::Proceed;
            }
            // The unshifted key of the physical key (`Ctrl+Shift+1` is '1', not '!').
            let base = widget
                .map(|w| w.display())
                .and_then(|d| d.translate_key(keycode, gdk::ModifierType::empty(), 0))
                .map_or(keyval, |(k, ..)| k);
            let Some(vk) = keymap::vk_from_keyval(base.into_glib()) else { return glib::Propagation::Proceed };
            let mods = Mods {
                ctrl: state.contains(gdk::ModifierType::CONTROL_MASK),
                shift: state.contains(gdk::ModifierType::SHIFT_MASK),
                alt: state.contains(gdk::ModifierType::ALT_MASK),
            };
            match reserved_combo(vk, mods, s.focus_mode.get(), &s.custom_keys.borrow()) {
                Some(combo) => {
                    s.emit(Event::ShellKeys(ShellKeys { combo }));
                    glib::Propagation::Stop
                }
                None => glib::Propagation::Proceed,
            }
        });
        self.root.add_controller(key);
    }

    fn view(&self, id: &str) -> Result<&webkit6::WebView> {
        self.tiles.get(id).map(|t| &t.view).ok_or_else(|| EngineError::not_found(id))
    }

    fn ui_view(&self, layer: UiLayer) -> Option<&UiView> {
        self.ui.iter().find(|u| u.layer == layer)
    }

    /// Re-stacks the visible tiles (bottom -> top by `z`, then frame order).
    fn restack(&mut self, frame_order: &[TileId]) {
        let mut visible: Vec<(i32, usize, &TileId)> = frame_order
            .iter()
            .enumerate()
            .filter_map(|(i, id)| {
                let t = self.tiles.get(id)?;
                t.wants_visible().then(|| (t.geom.as_ref().map_or(0, |g| g.z), i, id))
            })
            .collect();
        visible.sort();
        let order: Vec<TileId> = visible.into_iter().map(|(_, _, id)| id.clone()).collect();
        if order != self.stack {
            for id in &order {
                if let Some(t) = self.tiles.get(id) {
                    // Moving to the end of the child list = drawn (and picked) on top.
                    t.clip.insert_before(&self.layer, None::<&gtk::Widget>);
                }
            }
            self.stack = order;
        }
    }

    fn emit_blocked_counts(&mut self, force: bool, out: &mut Vec<HostNotice>) {
        if self.blocked_dirty.is_empty() {
            return;
        }
        let now = Instant::now();
        if !force && self.blocked_last_emit.is_some_and(|t| now.duration_since(t) < BLOCKED_COUNT_INTERVAL) {
            return;
        }
        self.blocked_last_emit = Some(now);
        let Some(b) = self.shared.blocker.clone() else {
            self.blocked_dirty.clear();
            return;
        };
        let mut ids: Vec<TileId> = self.blocked_dirty.drain().filter(|id| self.tiles.contains_key(id)).collect();
        ids.sort();
        for id in ids {
            let count = b.stats().tile_count(&id);
            out.push(HostNotice::Event(Event::TileBlockedCount(sl_ipc::TileBlockedCount { id, count })));
        }
    }

    /// Processes one queued item; tile items only if the tile generation still exists.
    fn process(&mut self, item: Internal, out: &mut Vec<HostNotice>) {
        match item {
            Internal::Notice(n) => out.push(n),
            Internal::FromTile { id, generation, item } => {
                if self.tiles.get(&id).is_some_and(|t| t.generation == generation) {
                    self.process(*item, out);
                } else if let Internal::Permission { request, .. } = *item {
                    request.deny();
                }
            }
            Internal::ContextMenu { id, local, kind, link, src, selection } => {
                let Some(t) = self.tiles.get(&id) else { return };
                // Tile local px -> GTK px -> the UI's CSS px.
                let (x, y) = t.place.to_client(local.0, local.1);
                let k = layers::css_scale();
                let (x, y) = (x / k, y / k);
                out.push(HostNotice::Event(Event::TileContextMenu(TileContextMenu {
                    id,
                    x,
                    y,
                    kind,
                    link_url: link,
                    src_url: src,
                    selection,
                })));
            }
            Internal::Snapshot { key, png, done } => {
                let url = format!("starlight://snapshot/{key}.png");
                self.shared.resources.put_snapshot(key, png);
                done(Ok(SnapshotHandle { url }));
            }
            Internal::Favicon { id, png } => {
                let Some(t) = self.tiles.get_mut(&id) else { return };
                t.favicon_seq += 1;
                let key = format!("{id}/{}", t.favicon_seq);
                let url = format!("starlight://favicon/{key}.png");
                self.shared.resources.put_favicon(key, png);
                out.push(HostNotice::Event(Event::TileFavicon(TileUrl { id, url })));
            }
            Internal::Permission { id, request, kind, origin } => {
                self.next_request += 1;
                let request_id = self.next_request;
                self.permissions.insert(request_id, PendingPermission { tile: id.clone(), request });
                out.push(HostNotice::Event(Event::TilePermission(TilePermission { id, request_id, kind, origin })));
            }
            Internal::Cosmetic { id } => {
                let css = self.shared.pending_css.borrow().get(&id).cloned();
                if let (Some(css), Some(t)) = (css, self.tiles.get(&id)) {
                    t.view.evaluate_javascript(
                        &crate::cosmetic::cosmetic_script(&css),
                        Some("starlight-adblock"),
                        None,
                        None::<&webkit6::gio::Cancellable>,
                        |_| {},
                    );
                }
            }
            Internal::Blocked { id } => {
                self.blocked_dirty.insert(id);
            }
            Internal::CssScaleChanged => {
                let frame = std::mem::take(&mut self.last_frame);
                if let Err(e) = self.apply_frame(&frame) {
                    tracing::warn!("re-colocando tarjetas: {e}");
                }
            }
            Internal::FindDone { id, matches } => {
                if let Some(done) = self.finds.remove(&id) {
                    done(Ok(FindResult { matches }));
                }
            }
        }
    }

    fn new_tile_view(&mut self, id: &str, generation: u64, opts: &TileOpts) -> Result<(webkit6::WebView, Rc<TileCtx>)> {
        let key = profile_key(opts.profile_id.as_deref(), opts.private)?;
        let (session, new_session) = self.profiles.session(&key);
        if new_session {
            downloads::attach(&session, &self.shared);
        }
        let settings = webkit6::Settings::new();
        settings.set_enable_developer_extras(true);
        settings.set_javascript_can_access_clipboard(false);
        settings.set_enable_back_forward_navigation_gestures(true);
        settings.set_enable_smooth_scrolling(true);
        settings.set_enable_webrtc(true);
        settings.set_enable_media_stream(true);
        let ucm = webkit6::UserContentManager::new();
        let view: webkit6::WebView = glib::Object::builder()
            .property("web-context", &self.tile_ctx)
            .property("network-session", &session)
            .property("user-content-manager", &ucm)
            .property("settings", &settings)
            .build();
        let ctx = TileCtx::new(&self.shared, id, generation, opts.profile_id.clone(), opts.private);
        tile_events::register(&view, &ctx);
        // Find-in-page results arrive as signals.
        if let Some(fc) = view.find_controller() {
            let c = ctx.clone();
            fc.connect_found_text(move |_, n| {
                c.push(Internal::FindDone { id: c.id.clone(), matches: i32::try_from(n).unwrap_or(i32::MAX) });
            });
            let c = ctx.clone();
            fc.connect_failed_to_find_text(move |_| c.push(Internal::FindDone { id: c.id.clone(), matches: 0 }));
        }
        self.shared.views.borrow_mut().insert(view.page_id(), id.to_owned());
        Ok((view, ctx))
    }
}

impl TileEngine for GtkEngine {
    fn create(&mut self, id: TileId, opts: TileOpts) -> Result<()> {
        if !sl_ipc::is_valid_tile_id(&id) {
            return Err(EngineError::bad_params("id de tarjeta no válido"));
        }
        if self.tiles.contains_key(&id) {
            return Err(EngineError::bad_params("la tarjeta ya existe"));
        }
        if !valid_url(&opts.url) {
            return Err(EngineError::bad_params("URL no permitida (solo http/https)"));
        }
        let key = profile_key(opts.profile_id.as_deref(), opts.private)?;
        self.next_generation += 1;
        self.next_serial += 1;
        let generation = self.next_generation;
        let (view, ctx) = self.new_tile_view(&id, generation, &opts)?;
        view.load_uri(&opts.url);
        tracing::info!(tile = %id, url = %opts.url, "creando tarjeta");
        let tile = Tile::new(key, generation, self.next_serial, view, ctx, &self.layer);
        self.tiles.insert(id, tile);
        Ok(())
    }

    fn navigate(&mut self, id: &str, nav: Nav) -> Result<()> {
        let view = self.view(id)?;
        match nav {
            Nav::Url { url } => {
                if !valid_url(&url) {
                    return Err(EngineError::bad_params("URL no permitida (solo http/https)"));
                }
                view.load_uri(&url);
            }
            Nav::Action(NavAction::Back) => view.go_back(),
            Nav::Action(NavAction::Forward) => view.go_forward(),
            Nav::Action(NavAction::Reload) => view.reload(),
            Nav::Action(NavAction::Stop) => view.stop_loading(),
        }
        Ok(())
    }

    /// `frame` is in the UI's CSS px; tiles are placed in GTK px (`* css_scale`).
    fn apply_frame(&mut self, frame: &[TileGeometry]) -> Result<()> {
        let now = Instant::now();
        let k = layers::css_scale();
        self.last_frame = frame.to_vec();
        if self.focus_anim.as_ref().is_some_and(|(_, _, at)| now.duration_since(*at) > FOCUS_ANIM_STALE) {
            self.focus_anim = None;
        }
        let mut order = Vec::with_capacity(frame.len());
        let mut in_frame = HashSet::with_capacity(frame.len());
        for g in frame {
            if let Err(e) = g.validate() {
                tracing::warn!(tile = %g.id, "geometría rechazada: {e}");
                continue;
            }
            if in_frame.contains(&g.id) {
                tracing::warn!(tile = %g.id, "id duplicado en el frame (se ignora)");
                continue;
            }
            let Some(t) = self.tiles.get_mut(&g.id) else {
                if self.warned_unknown.insert(g.id.clone()) {
                    tracing::warn!(tile = %g.id, "frame con una tarjeta desconocida (se ignora)");
                }
                continue;
            };
            let animate = self.focus_anim.as_ref().is_some_and(|(id, _, _)| *id == g.id)
                && t.anim.is_none()
                && t.geom.as_ref().is_some_and(|old| old.rect != g.rect.scaled(k) && old.visible);
            let mut gk = g.clone();
            gk.rect = g.rect.scaled(k);
            gk.radius = g.radius * k;
            match self.focus_anim.take() {
                Some((_, duration, _)) if animate => t.animate_to(gk, duration, now),
                other => {
                    self.focus_anim = other;
                    t.apply_geometry(gk, &self.layer, &mut self.styles, now);
                }
            }
            in_frame.insert(g.id.clone());
            order.push(g.id.clone());
        }
        // A frame carries every web tile: the missing ones are hidden.
        for (id, t) in self.tiles.iter_mut() {
            if !in_frame.contains(id)
                && let Some(g) = &mut t.geom
            {
                g.visible = false;
            }
            t.sync_visibility();
        }
        self.restack(&order);
        Ok(())
    }

    fn resize(&mut self, id: &str, size: Size) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        if let Some(mut g) = t.geom.clone() {
            let k = layers::css_scale();
            g.rect.w = f64::from(size.w.max(1)) * k;
            g.rect.h = f64::from(size.h.max(1)) * k;
            g.resizing = false;
            t.apply_geometry(g, &self.layer, &mut self.styles, Instant::now());
        }
        Ok(())
    }

    fn send_input(&mut self, _id: &str, _input: InputEvent) -> Result<()> {
        // GTK delivers input to each webview directly.
        Ok(())
    }

    fn focus(&mut self, id: &str) -> Result<()> {
        self.view(id)?.grab_focus();
        Ok(())
    }

    fn snapshot(&mut self, id: &str, done: Completion<SnapshotHandle>) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.snapshot_seq += 1;
        let key = format!("{id}/{}", t.snapshot_seq);
        let ctx = t.ctx.clone();
        t.view.snapshot(
            webkit6::SnapshotRegion::Visible,
            webkit6::SnapshotOptions::NONE,
            None::<&webkit6::gio::Cancellable>,
            move |r| match r {
                Ok(tex) => {
                    let png = tex.save_to_png_bytes().to_vec();
                    ctx.push(Internal::Snapshot { key, png, done });
                }
                Err(e) => {
                    tracing::debug!(tile = %ctx.id, "captura: {e}");
                    done(Err(EngineError::new(codes::INTERNAL, "no se pudo capturar la tarjeta")));
                }
            },
        );
        Ok(())
    }

    fn set_muted(&mut self, id: &str, muted: bool) -> Result<()> {
        self.view(id)?.set_is_muted(muted);
        Ok(())
    }

    fn set_zoom(&mut self, id: &str, factor: f64) -> Result<()> {
        if !(0.25..=5.0).contains(&factor) {
            return Err(EngineError::bad_params("zoom fuera de [0.25, 5]"));
        }
        self.view(id)?.set_zoom_level(factor);
        Ok(())
    }

    fn find(&mut self, id: &str, q: FindQuery, done: Completion<FindResult>) -> Result<()> {
        let fc = self.view(id)?.find_controller().ok_or_else(|| EngineError::unsupported("Buscar en la página"))?;
        if q.query.is_empty() {
            fc.search_finish();
            self.find_terms.remove(id);
            done(Ok(FindResult { matches: 0 }));
            return Ok(());
        }
        if let Some(prev) = self.finds.remove(id) {
            prev(Ok(FindResult { matches: 0 }));
        }
        self.finds.insert(id.to_owned(), done);
        let same = self.find_terms.get(id).is_some_and(|(t, c)| *t == q.query && *c == q.match_case);
        if same {
            if q.forward { fc.search_next() } else { fc.search_previous() }
        } else {
            let mut opts = webkit6::FindOptions::WRAP_AROUND;
            if !q.match_case {
                opts |= webkit6::FindOptions::CASE_INSENSITIVE;
            }
            if !q.forward {
                opts |= webkit6::FindOptions::BACKWARDS;
            }
            fc.search(&q.query, opts.bits(), MAX_FIND_MATCHES);
            self.find_terms.insert(id.to_owned(), (q.query, q.match_case));
        }
        Ok(())
    }

    fn print(&mut self, id: &str) -> Result<()> {
        let view = self.view(id)?.clone();
        // `run_dialog` spins a nested main loop: run it outside the engine borrow.
        glib::idle_add_local_once(move || {
            let window = view.root().and_then(|r| r.downcast::<gtk::Window>().ok());
            webkit6::PrintOperation::new(&view).run_dialog(window.as_ref());
        });
        Ok(())
    }

    fn devtools(&mut self, id: &str) -> Result<()> {
        let inspector = self.view(id)?.inspector().ok_or_else(|| EngineError::unsupported("Herramientas de desarrollo"))?;
        inspector.show();
        Ok(())
    }

    fn suspend(&mut self, id: &str) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.suspended = true;
        t.sync_visibility();
        Ok(())
    }

    fn resume(&mut self, id: &str) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.suspended = false;
        t.sync_visibility();
        Ok(())
    }

    fn destroy(&mut self, id: &str) -> Result<()> {
        let t = self.tiles.remove(id).ok_or_else(|| EngineError::not_found(id))?;
        self.shared.views.borrow_mut().remove(&t.view.page_id());
        self.shared.pending_css.borrow_mut().remove(id);
        self.layer.remove(&t.clip);
        t.view.try_close();
        self.styles.remove(t.serial);
        self.shared.resources.drop_snapshots(id);
        if let Some(b) = &self.shared.blocker {
            b.stats().remove_tile(id);
        }
        self.blocked_dirty.remove(id);
        self.find_terms.remove(id);
        if let Some(done) = self.finds.remove(id) {
            done(Err(EngineError::not_found(id)));
        }
        let pending: Vec<u64> = self.permissions.iter().filter(|(_, p)| p.tile == id).map(|(k, _)| *k).collect();
        for k in pending {
            if let Some(p) = self.permissions.remove(&k) {
                p.request.deny();
            }
        }
        self.stack.retain(|s| s != id);
        if t.key.private && !self.tiles.values().any(|o| o.key == t.key) {
            self.profiles.release_private(&t.key);
        }
        tracing::info!(tile = %id, "tarjeta destruida");
        Ok(())
    }

    fn hit_test(&self, x: f64, y: f64) -> Option<TileId> {
        self.stack.iter().rev().find(|id| self.tiles.get(*id).is_some_and(|t| t.place.contains(x, y))).cloned()
    }
}

impl HostEngine for GtkEngine {
    /// GTK px per UI CSS px (what the demo and the shell scale by).
    fn dpr(&self) -> f64 {
        layers::css_scale()
    }

    fn create_ui(&mut self) -> Result<()> {
        for layer in [UiLayer::Base, UiLayer::Overlay] {
            let url = ui_view::ui_url(layer, self.dev);
            tracing::info!(?layer, %url, "creando webview de UI");
            let v = ui_view::create(layer, self.dev, &self.ui_ctx, &self.ui_session, &self.shared);
            match layer {
                UiLayer::Base => self.root.set_child(Some(&v.view)),
                UiLayer::Overlay => {
                    self.root.add_overlay(&v.view);
                    self.root.set_measure_overlay(&v.view, false);
                }
            }
            v.view.load_uri(&url);
            self.ui.push(v);
        }
        Ok(())
    }

    fn post_to_ui(&self, layer: UiLayer, json: &str) -> Result<()> {
        let v = self.ui_view(layer).ok_or_else(|| EngineError::new(codes::NOT_READY, "la UI todavía no existe"))?;
        let script = format!("window.__starlightDeliver && window.__starlightDeliver({json});");
        v.view.evaluate_javascript(&script, None, None, None::<&webkit6::gio::Cancellable>, move |r| {
            if let Err(e) = r {
                tracing::debug!(?layer, "entrega IPC a la UI: {e}");
            }
        });
        Ok(())
    }

    fn focus_ui(&self, layer: UiLayer) -> Result<()> {
        let v = self.ui_view(layer).ok_or_else(|| EngineError::new(codes::NOT_READY, "la UI todavía no existe"))?;
        v.view.grab_focus();
        Ok(())
    }

    fn set_focus_mode(&mut self, on: bool, animate: Option<(TileId, Duration)>) {
        self.shared.focus_mode.set(on);
        self.focus_anim = animate.map(|(id, d)| (id, d, Instant::now()));
    }

    fn focus_mode(&self) -> bool {
        self.shared.focus_mode.get()
    }

    fn set_reserved_keys(&self, combos: Vec<crate::keys::Combo>) {
        *self.shared.custom_keys.borrow_mut() = combos;
    }

    fn reserved_keys(&self) -> Vec<crate::keys::Combo> {
        self.shared.custom_keys.borrow().clone()
    }

    fn media_command(&self, id: &str, play: bool) -> Result<()> {
        let js = if play {
            "document.querySelectorAll('video,audio').forEach(m=>{if(m.paused&&m.currentTime>0)m.play().catch(()=>{})})"
        } else {
            "document.querySelectorAll('video,audio').forEach(m=>m.pause())"
        };
        self.view(id)?.evaluate_javascript(js, Some("starlight-host"), None, None::<&webkit6::gio::Cancellable>, |_| {});
        Ok(())
    }

    fn permission_tile(&self, request_id: u64) -> Option<&str> {
        self.permissions.get(&request_id).map(|p| p.tile.as_str())
    }

    fn permission_response(&mut self, tile: Option<&str>, request_id: u64, decision: PermissionDecision) -> Result<()> {
        if tile.is_some_and(|t| self.permission_tile(request_id) != Some(t)) {
            return Err(EngineError::new(codes::NOT_FOUND, "no hay una petición de permiso así para esa tarjeta"));
        }
        let p = self
            .permissions
            .remove(&request_id)
            .ok_or_else(|| EngineError::new(codes::NOT_FOUND, "no hay una petición de permiso pendiente con ese id"))?;
        match decision {
            PermissionDecision::Allow => p.request.allow(),
            PermissionDecision::Deny | PermissionDecision::Default => p.request.deny(),
        }
        Ok(())
    }

    fn profile_op(&mut self, profile_id: Option<&str>, private: bool, op: ProfileOp) {
        if matches!(op, ProfileOp::Delete { .. })
            && let Ok(key) = profile_key(profile_id, private)
        {
            // Deleting a profile closes its tiles first.
            let ids: Vec<TileId> = self.tiles.iter().filter(|(_, t)| t.key == key).map(|(id, _)| id.clone()).collect();
            for id in ids {
                let _ = self.destroy(&id);
            }
        }
        self.profiles.run(profile_id, private, op);
    }

    fn pump(&mut self) -> Vec<HostNotice> {
        self.shared.wake_pending.set(false);
        let mut out = Vec::new();
        loop {
            let item = self.shared.queue.borrow_mut().pop_front();
            let Some(item) = item else { break };
            self.process(item, &mut out);
        }
        self.emit_blocked_counts(false, &mut out);
        out
    }

    fn tick(&mut self) -> Result<()> {
        let now = Instant::now();
        for t in self.tiles.values_mut() {
            t.step(&self.layer, &mut self.styles, now);
        }
        Ok(())
    }

    fn animating(&self) -> bool {
        self.tiles.values().any(|t| t.anim.is_some())
    }

    fn blocked_counts_pending(&self) -> bool {
        !self.blocked_dirty.is_empty()
    }

    fn flush_blocked_counts(&mut self) -> Vec<HostNotice> {
        let mut out = Vec::new();
        self.emit_blocked_counts(false, &mut out);
        out
    }

    fn shutdown(&mut self) {
        if std::mem::replace(&mut self.shut_down, true) {
            return;
        }
        for (_, p) in self.permissions.drain() {
            p.request.deny();
        }
        for (_, done) in self.finds.drain() {
            done(Err(EngineError::new(codes::INTERNAL, "cerrando")));
        }
        let ids: Vec<TileId> = self.tiles.keys().cloned().collect();
        for id in ids {
            let _ = self.destroy(&id);
        }
        for u in self.ui.drain(..) {
            u.view.try_close();
        }
    }
}
