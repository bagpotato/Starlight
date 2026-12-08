//! `TileEngine` over WebView2 in visual-hosting (composition) mode.

mod adblock;
pub mod env;
mod input;
mod profiles;
mod tile;
mod tile_events;
mod ui_view;
mod util;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use sl_ipc::{
    ContextMenuKind, Event, FindResult, PermissionDecision, PermissionKind, TileContextMenu, TilePermission, UiLayer,
    codes,
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{CapturePreviewCompletedHandler, CreateCoreWebView2CompositionControllerCompletedHandler};
use webview2_com::{FindStartCompletedHandler, TrySuspendCompletedHandler};
use windows::Win32::Foundation::{E_POINTER, HWND, POINT, RECT};
use windows::Win32::System::Com::{IDataObject, IStream, STATFLAG_NONAME, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::HCURSOR;
use windows::core::{HSTRING, IUnknown, Interface};

pub use profiles::{ClearKinds, ProfileKey, ProfileOp};
pub use crate::resources::{APP_ORIGIN, DEV_ORIGIN};
pub use crate::host::{BLOCKED_COUNT_INTERVAL, DragOp, HostNotice, InputTarget};

use crate::composition::{Compositor, TileVisual, clip_layer};
use crate::geometry::Placement;
use crate::{
    Completion, EngineError, FindQuery, InputEvent, Nav, NavAction, Rect, Result, Size, SnapshotHandle, TileEngine,
    TileGeometry, TileId, TileOpts,
};
use tile::{Live, Tile};
use ui_view::UiView;

/// Work produced by WebView2 callbacks, processed in [`Wv2Engine::pump`].
pub(crate) enum Internal {
    TileController {
        id: TileId,
        generation: u64,
        result: windows::core::Result<ICoreWebView2CompositionController>,
    },
    UiController {
        layer: UiLayer,
        result: windows::core::Result<ICoreWebView2CompositionController>,
    },
    Notice(HostNotice),
    /// Anything produced by a tile's handlers, tagged with the tile generation;
    /// dropped (permissions: denied) if that tile no longer exists.
    FromTile {
        id: TileId,
        generation: u64,
        item: Box<Internal>,
    },
    ContextMenu {
        id: TileId,
        local: (i32, i32),
        kind: ContextMenuKind,
        link: Option<String>,
        src: Option<String>,
        selection: Option<String>,
    },
    /// A finished `CapturePreview` (`key` = `<tileId>/<n>`). Always wrapped in
    /// `FromTile`, so a late capture of a closed tile is never stored.
    Snapshot {
        key: String,
        png: Vec<u8>,
        done: crate::Completion<SnapshotHandle>,
    },
    /// Favicon PNG of a tile (served as `starlight://favicon/<id>/<n>.png`).
    Favicon {
        id: TileId,
        png: Vec<u8>,
    },
    Permission {
        id: TileId,
        args: ICoreWebView2PermissionRequestedEventArgs,
        deferral: ICoreWebView2Deferral,
        kind: PermissionKind,
        origin: String,
    },
    /// The ad blocker's count of a tile changed (blocked request, or reset on navigation).
    Blocked {
        id: TileId,
    },
    /// A hidden profile helper webview was created (`profiles.rs`).
    HelperController {
        key: ProfileKey,
        result: windows::core::Result<ICoreWebView2CompositionController>,
    },
    /// Every operation on a profile helper completed.
    HelperIdle {
        key: ProfileKey,
    },
}

/// State shared with WebView2 callbacks (never borrowed across a WebView2 call).
pub(crate) struct Shared {
    queue: RefCell<VecDeque<Internal>>,
    wake: Box<dyn Fn() -> bool>,
    wake_pending: Cell<bool>,
    focus_mode: Cell<bool>,
    /// Extra reserved shortcuts registered by the UI (`shell.setReservedKeys`).
    custom_keys: RefCell<Vec<crate::keys::Combo>>,
    next_download: Cell<u64>,
    /// Milliseconds since the epoch at engine start (unique download ids).
    run_id: u128,
    resources: crate::resources::Resources,
    /// Shared ad/tracker blocker (tiles only).
    pub(crate) blocker: Option<Arc<sl_adblock::Blocker>>,
    /// Installed widget packages served as `starlight-widget://` to the base UI.
    pub(crate) widgets: Option<Arc<RwLock<sl_widgets::WidgetResources>>>,
}

impl Shared {
    pub(crate) fn push(&self, item: Internal) {
        self.queue.borrow_mut().push_back(item);
        // If the wake-up could not be posted, don't stay "pending" forever: the
        // next push tries again.
        if !self.wake_pending.replace(true) && !(self.wake)() {
            self.wake_pending.set(false);
        }
    }

    pub(crate) fn emit(&self, e: Event) {
        self.push(Internal::Notice(HostNotice::Event(e)));
    }
}

/// Max size of a captured PNG read back from WebView2.
const MAX_SNAPSHOT: u64 = 32 * 1024 * 1024;
/// Max size of a favicon PNG.
pub(crate) const MAX_FAVICON: u64 = 1024 * 1024;

/// One element under the window's UIA root (UI base, a tile, the overlay).
pub struct AutomationChild {
    pub target: InputTarget,
    /// Accessible name ("Tarjeta: <title>").
    pub name: String,
    /// Client px: left, top, right, bottom.
    pub rect: (f64, f64, f64, f64),
    /// Screen px per page px (the visual's transform scale; 1 for UI layers).
    pub scale: (f64, f64),
    /// The webview's own `AutomationProvider` (page content), if available.
    pub provider: Option<IUnknown>,
    /// Paint order for hit testing (higher = on top): base 0, tiles 1.. in their
    /// DirectComposition stacking order, overlay last.
    pub z: usize,
}

struct PendingPermission {
    tile: TileId,
    args: ICoreWebView2PermissionRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

pub struct EngineConfig {
    pub hwnd: HWND,
    /// Load the UI from the Vite dev server (`STARLIGHT_DEV=1`).
    pub dev: bool,
    /// Called (at most once per pump) when callbacks queued work; must post a
    /// message to the window so the shell calls [`Wv2Engine::pump`]. Returns
    /// whether the message was posted.
    pub wake: Box<dyn Fn() -> bool>,
    /// Ad/tracker blocker shared by every tile (`None` = no network filtering).
    pub blocker: Option<Arc<sl_adblock::Blocker>>,
    /// Mounted widget packages (`None` = the `starlight-widget://` scheme serves nothing).
    pub widgets: Option<Arc<RwLock<sl_widgets::WidgetResources>>>,
}

pub struct Wv2Engine {
    hwnd: HWND,
    dev: bool,
    comp: Rc<Compositor>,
    env: ICoreWebView2Environment,
    env3: ICoreWebView2Environment3,
    shared: Rc<Shared>,
    tiles: HashMap<TileId, Tile>,
    /// Bottom -> top ids of the tiles currently attached to the visual tree.
    stack: Vec<TileId>,
    ui: Vec<UiView>,
    client: (u32, u32),
    dpr: f64,
    next_generation: u64,
    next_request: u64,
    permissions: HashMap<u64, PendingPermission>,
    warned_unknown: std::collections::HashSet<TileId>,
    /// Next frame moving this tile is animated (shell.setFocusMode with an id).
    focus_anim: Option<(TileId, Duration, Instant)>,
    /// Tiles whose `tile.blockedCount` changed since the last emission (throttled).
    blocked_dirty: std::collections::HashSet<TileId>,
    blocked_last_emit: Option<Instant>,
    /// Hidden webviews used to reach a profile without tiles (`profiles.rs`).
    helpers: HashMap<ProfileKey, profiles::Helper>,
}

/// A requested focus animation that never got a moving frame is dropped after this.
const FOCUS_ANIM_STALE: Duration = Duration::from_secs(1);

impl Wv2Engine {
    pub fn new(cfg: EngineConfig, comp: Rc<Compositor>, dpr: f64, client: (u32, u32)) -> Result<Self> {
        let env = env::create_environment()?;
        let env3: ICoreWebView2Environment3 = env
            .cast()
            .map_err(|_| EngineError::unsupported("ICoreWebView2Environment3 (modo composición)"))?;
        if let Ok(v) = util::get_string(|p| unsafe { env.BrowserVersionString(p) }) {
            tracing::info!("runtime WebView2 {v}");
        }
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
            resources: crate::resources::Resources::new(cfg.dev),
            blocker: cfg.blocker,
            widgets: cfg.widgets,
        });
        Ok(Self {
            hwnd: cfg.hwnd,
            dev: cfg.dev,
            comp,
            env,
            env3,
            shared,
            tiles: HashMap::new(),
            stack: Vec::new(),
            ui: Vec::new(),
            client,
            dpr,
            next_generation: 0,
            next_request: 0,
            permissions: HashMap::new(),
            warned_unknown: Default::default(),
            focus_anim: None,
            blocked_dirty: Default::default(),
            blocked_last_emit: None,
            helpers: HashMap::new(),
        })
    }

    pub fn compositor(&self) -> &Compositor {
        &self.comp
    }

    pub fn dpr(&self) -> f64 {
        self.dpr
    }

    pub fn has_ui_dist(&self) -> bool {
        self.shared.resources.has_ui_dist()
    }

    /// Focus mode on/off (`Esc` reserved while on). With `animate = Some((id, d))`
    /// the next frame that moves tile `id` is animated by DirectComposition over `d`.
    pub fn set_focus_mode(&mut self, on: bool, animate: Option<(TileId, Duration)>) {
        self.shared.focus_mode.set(on);
        self.focus_anim = animate.filter(|(_, d)| !d.is_zero()).map(|(id, d)| (id, d, Instant::now()));
    }

    /// Whether an animation is running or armed (the shell keeps ticking).
    pub fn animating(&self) -> bool {
        self.focus_anim.is_some() || self.tiles.values().any(|t| t.anim_until.is_some())
    }

    /// Per-vsync housekeeping: finishes ended animations (real `put_Bounds`).
    pub fn tick(&mut self) -> Result<()> {
        let now = Instant::now();
        if self.focus_anim.as_ref().is_some_and(|(_, _, at)| now.duration_since(*at) > FOCUS_ANIM_STALE) {
            self.focus_anim = None;
        }
        let dpr = self.dpr;
        let mut changed = false;
        for (id, t) in self.tiles.iter_mut() {
            match t.start_pending_animation(self.comp.device(), now) {
                Ok(true) => {
                    tracing::info!(tile = %id, "animación de foco iniciada tras el redimensionado previo");
                    changed = true;
                }
                Ok(false) => {}
                Err(e) => tracing::warn!(tile = %id, "inicio de animación: {e}"),
            }
            match t.finish_animation(dpr, now) {
                Ok(true) => {
                    tracing::info!(tile = %id, "animación de foco terminada (put_Bounds final)");
                    changed = true;
                }
                Ok(false) => {}
                Err(e) => tracing::warn!(tile = %id, "fin de animación: {e}"),
            }
        }
        if changed {
            self.comp.commit()?;
        }
        Ok(())
    }

    /// Children of the window's UIA root in reading order: UI base, visible tiles
    /// (top-to-bottom, left-to-right), overlay.
    pub fn automation_children(&mut self) -> Vec<AutomationChild> {
        let client = (0.0, 0.0, f64::from(self.client.0), f64::from(self.client.1));
        let overlay_z = self.stack.len() + 1;
        let ui_child = |u: &UiView| AutomationChild {
            z: if u.layer == UiLayer::Base { 0 } else { overlay_z },
            target: InputTarget::Ui(u.layer),
            name: match u.layer {
                UiLayer::Base => "Lienzo de Starlight".to_owned(),
                UiLayer::Overlay => "Superposición de Starlight".to_owned(),
            },
            rect: client,
            scale: (1.0, 1.0),
            provider: u.live.as_ref().and_then(|l| automation_provider(&l.cc)),
        };
        let mut out: Vec<AutomationChild> =
            self.ui.iter().filter(|u| u.layer == UiLayer::Base && u.live.is_some()).map(ui_child).collect();
        let mut tiles: Vec<(i64, i64, AutomationChild)> = Vec::new();
        for (z, id) in self.stack.iter().enumerate() {
            let Some(t) = self.tiles.get_mut(id) else { continue };
            let Some(live) = &t.live else { continue };
            if t.automation.is_none() {
                t.automation = automation_provider(&live.cc);
            }
            let (l, top) = t.place.to_client(0.0, 0.0);
            let (r, b) = t.place.to_client(t.place.bw, t.place.bh);
            let name = match t.title.as_deref().filter(|s| !s.is_empty()) {
                Some(title) => format!("Tarjeta: {title}"),
                None => format!("Tarjeta: {}", t.opts.url),
            };
            let child = AutomationChild {
                target: InputTarget::Tile(id.clone()),
                name,
                rect: (l, top, r, b),
                scale: (t.place.kx, t.place.ky),
                provider: t.automation.clone(),
                z: z + 1,
            };
            tiles.push((top.round() as i64, l.round() as i64, child));
        }
        tiles.sort_by_key(|(y, x, _)| (*y, *x));
        out.extend(tiles.into_iter().map(|(_, _, c)| c));
        out.extend(self.ui.iter().filter(|u| u.layer == UiLayer::Overlay && u.live.is_some()).map(ui_child));
        out
    }

    /// UIA provider of the webview that owns `hwnd` (one of WebView2's internal
    /// `Chrome_WidgetWin_0` child windows), for `IRawElementProviderHwndOverride`.
    pub fn automation_provider_for_window(&self, hwnd: HWND) -> Option<IUnknown> {
        let env4: ICoreWebView2Environment4 = self.env.cast().ok()?;
        unsafe { env4.GetAutomationProviderForWindow(hwnd) }.ok()
    }

    /// Forwards an OLE drag & drop step to a webview (point in client px).
    #[allow(clippy::too_many_arguments)]
    pub fn drag(
        &self,
        target: &InputTarget,
        op: DragOp,
        data: Option<&IDataObject>,
        key_state: u32,
        x: f64,
        y: f64,
        effect: &mut u32,
    ) -> Result<()> {
        let identity;
        let (cc, place) = match target {
            InputTarget::Ui(l) => {
                let live =
                    self.ui_view(*l).and_then(|u| u.live.as_ref()).ok_or_else(|| EngineError::not_ready("ui"))?;
                let (w, h) = (f64::from(self.client.0), f64::from(self.client.1));
                identity = Placement::compute(Rect::new(0.0, 0.0, w, h), self.client, 1.0, 0.0);
                (&live.cc, &identity)
            }
            InputTarget::Tile(id) => {
                let t = self.tile(id)?;
                (&t.live.as_ref().ok_or_else(|| EngineError::not_ready(id))?.cc, &t.place)
            }
        };
        let cc3: ICoreWebView2CompositionController3 =
            cc.cast().map_err(|_| EngineError::unsupported("arrastrar y soltar (CompositionController3)"))?;
        let (lx, ly) = place.to_local(x, y);
        let pt = POINT { x: lx.round() as i32, y: ly.round() as i32 };
        unsafe {
            match (op, data) {
                (DragOp::Enter, Some(d)) => cc3.DragEnter(d, key_state, pt, effect)?,
                (DragOp::Over, _) => cc3.DragOver(key_state, pt, effect)?,
                (DragOp::Leave, _) => cc3.DragLeave()?,
                (DragOp::Drop, Some(d)) => cc3.Drop(d, key_state, pt, effect)?,
                _ => return Err(EngineError::new(codes::BAD_PARAMS, "arrastre sin datos")),
            }
        }
        Ok(())
    }

    /// Replaces the UI-registered reserved shortcuts (`shell.setReservedKeys`).
    pub fn set_reserved_keys(&self, combos: Vec<crate::keys::Combo>) {
        *self.shared.custom_keys.borrow_mut() = combos;
    }

    pub fn reserved_keys(&self) -> Vec<crate::keys::Combo> {
        self.shared.custom_keys.borrow().clone()
    }

    pub fn focus_mode(&self) -> bool {
        self.shared.focus_mode.get()
    }

    // ------------------------------------------------------------------ UI layers

    /// Starts creating both UI webviews (asynchronous; ready after a few pumps).
    pub fn create_ui(&mut self) -> Result<()> {
        for layer in [UiLayer::Base, UiLayer::Overlay] {
            let url = ui_view::ui_url(layer, self.dev);
            tracing::info!(?layer, %url, "creando webview de UI");
            self.ui.push(UiView { layer, url, live: None });
            let s = self.shared.clone();
            let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |hr, cc| {
                s.push(Internal::UiController { layer, result: hr.and_then(|_| cc.ok_or(E_POINTER.into())) });
                Ok(())
            }));
            // The UI lives in its own WebView2 profile: no cookies, storage, cache
            // or permissions shared with web tiles (audit S5).
            match self.env.cast::<ICoreWebView2Environment10>() {
                Ok(env10) => unsafe {
                    let o = env10.CreateCoreWebView2ControllerOptions()?;
                    o.SetProfileName(&HSTRING::from(crate::policy::UI_PROFILE_NAME))?;
                    env10.CreateCoreWebView2CompositionControllerWithOptions(self.hwnd, &o, &handler)?;
                },
                Err(_) => {
                    tracing::warn!("runtime sin perfiles: la UI comparte el perfil por defecto");
                    unsafe { self.env3.CreateCoreWebView2CompositionController(self.hwnd, &handler)? };
                }
            }
        }
        Ok(())
    }

    fn ui_view(&self, layer: UiLayer) -> Option<&UiView> {
        self.ui.iter().find(|u| u.layer == layer)
    }

    fn layer_visual(&self, layer: UiLayer) -> &windows::Win32::Graphics::DirectComposition::IDCompositionVisual {
        match layer {
            UiLayer::Base => &self.comp.base,
            UiLayer::Overlay => &self.comp.overlay,
        }
    }

    fn setup_ui(&mut self, layer: UiLayer, cc: ICoreWebView2CompositionController) -> Result<()> {
        let live = Live::from_composition(cc)?;
        let url = self.ui_view(layer).map(|u| u.url.clone()).unwrap_or_default();
        let r = (|| -> Result<()> {
            unsafe { live.cc.SetRootVisualTarget(self.layer_visual(layer))? };
            live.set_dpr(self.dpr)?;
            live.set_bounds(self.client.0, self.client.1)?;
            unsafe { live.ctrl.SetIsVisible(true)? };
            ui_view::setup(&live, layer, &url, self.dev, &self.env, &self.shared)?;
            clip_layer(self.layer_visual(layer), self.client.0 as f32, self.client.1 as f32)?;
            self.comp.commit()?;
            Ok(())
        })();
        if let Err(e) = r {
            live.close(); // never leak a half-configured controller
            return Err(e);
        }
        if let Some(u) = self.ui.iter_mut().find(|u| u.layer == layer) {
            u.live = Some(live);
        }
        tracing::info!(?layer, "webview de UI lista");
        Ok(())
    }

    /// Posts a JSON message to one UI webview (no-op until it exists).
    pub fn post_to_ui(&self, layer: UiLayer, json: &str) -> Result<()> {
        if let Some(live) = self.ui_view(layer).and_then(|u| u.live.as_ref()) {
            unsafe { live.wv.PostWebMessageAsJson(&HSTRING::from(json))? };
        }
        Ok(())
    }

    pub fn ui_is_created(&self, layer: UiLayer) -> bool {
        self.ui_view(layer).is_some_and(|u| u.live.is_some())
    }

    pub fn focus_ui(&self, layer: UiLayer) -> Result<()> {
        if let Some(live) = self.ui_view(layer).and_then(|u| u.live.as_ref()) {
            unsafe { live.ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)? };
        }
        Ok(())
    }

    pub fn send_ui_input(&self, layer: UiLayer, input: InputEvent) -> Result<()> {
        if let Some(live) = self.ui_view(layer).and_then(|u| u.live.as_ref()) {
            let (w, h) = (f64::from(self.client.0), f64::from(self.client.1));
            let identity = Placement::compute(Rect::new(0.0, 0.0, w, h), self.client, 1.0, 0.0);
            input::forward(&self.env3, &live.cc, &identity, input)?;
        }
        Ok(())
    }

    /// Window client size (physical px) and device pixel ratio changed.
    pub fn set_client(&mut self, client: (u32, u32), dpr: f64) -> Result<()> {
        let client = (client.0.max(1), client.1.max(1));
        let dpr_changed = (dpr - self.dpr).abs() > f64::EPSILON;
        self.client = client;
        self.dpr = dpr;
        for u in &self.ui {
            if let Some(l) = &u.live {
                if dpr_changed {
                    l.set_dpr(dpr)?;
                }
                l.set_bounds(client.0, client.1)?;
            }
        }
        for layer in [UiLayer::Base, UiLayer::Overlay] {
            clip_layer(self.layer_visual(layer), client.0 as f32, client.1 as f32)?;
        }
        if dpr_changed {
            for t in self.tiles.values() {
                if let Some(l) = &t.live {
                    l.set_dpr(dpr)?;
                }
            }
            // Re-apply the last frame so rects are re-scaled with the new ratio.
            let frame: Vec<TileGeometry> = self.tiles.values().filter_map(|t| t.geom.clone()).collect();
            return self.apply_frame(&frame);
        }
        self.comp.commit()?;
        Ok(())
    }

    /// Current cursor of a target, as reported by WebView2.
    pub fn cursor(&self, target: &InputTarget) -> Option<HCURSOR> {
        let cc = match target {
            InputTarget::Ui(l) => &self.ui_view(*l)?.live.as_ref()?.cc,
            InputTarget::Tile(id) => &self.tiles.get(id)?.live.as_ref()?.cc,
        };
        let mut h = HCURSOR::default();
        unsafe { cc.Cursor(&mut h).ok()? };
        (!h.is_invalid()).then_some(h)
    }

    pub fn tile_ids(&self) -> impl Iterator<Item = &TileId> {
        self.tiles.keys()
    }

    // ------------------------------------------------------------------ pump

    /// Processes queued callback work. Returns notices for the shell.
    pub fn pump(&mut self) -> Vec<HostNotice> {
        self.shared.wake_pending.set(false);
        let mut out = Vec::new();
        loop {
            // Never hold the queue borrow while processing (processing may enqueue).
            let item = self.shared.queue.borrow_mut().pop_front();
            let Some(item) = item else { break };
            self.process(item, &mut out);
        }
        self.emit_blocked_counts(false, &mut out);
        out
    }

    /// Whether `tile.blockedCount` updates are waiting for the throttle interval (the shell
    /// then calls [`Self::flush_blocked_counts`] a bit later).
    pub fn blocked_counts_pending(&self) -> bool {
        !self.blocked_dirty.is_empty()
    }

    /// Emits pending `tile.blockedCount` events if the throttle interval has passed.
    pub fn flush_blocked_counts(&mut self) -> Vec<HostNotice> {
        let mut out = Vec::new();
        self.emit_blocked_counts(false, &mut out);
        out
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

    fn process(&mut self, item: Internal, out: &mut Vec<HostNotice>) {
        match item {
            Internal::FromTile { id, generation, item } => {
                if self.tiles.get(&id).is_some_and(|t| t.generation == generation) {
                    self.process(*item, out);
                } else if let Internal::Permission { args, deferral, .. } = *item {
                    // The tile is gone: never leave a request hanging, never allow.
                    deny_and_complete(&args, &deferral);
                } else if let Internal::Snapshot { done, .. } = *item {
                    // Closed (or recreated) tile: drop the PNG, still answer the caller.
                    done(Err(EngineError::not_found(&id)));
                } else {
                    tracing::trace!(tile = %id, "evento tardío de una tarjeta cerrada descartado");
                }
            }
            Internal::Notice(n) => {
                match &n {
                    HostNotice::Event(Event::TileTitle(tt)) => {
                        if let Some(t) = self.tiles.get_mut(&tt.id) {
                            t.title = Some(tt.title.clone());
                        }
                    }
                    // A new document: the previous find session no longer applies.
                    HostNotice::Navigated { id, .. } => {
                        if let Some(t) = self.tiles.get_mut(id) {
                            t.find_term = None;
                        }
                    }
                    _ => {}
                }
                out.push(n)
            }
            Internal::UiController { layer, result } => match result {
                Ok(cc) => {
                    if let Err(e) = self.setup_ui(layer, cc) {
                        tracing::error!(?layer, "no se pudo preparar la UI: {e}");
                    }
                }
                Err(e) => tracing::error!(?layer, "no se pudo crear la webview de UI: {e}"),
            },
            Internal::TileController { id, generation, result } => self.on_tile_controller(id, generation, result),
            Internal::ContextMenu { id, local, kind, link, src, selection } => {
                if let Some(t) = self.tiles.get(&id) {
                    let (cx, cy) = t.place.to_client(f64::from(local.0), f64::from(local.1));
                    out.push(HostNotice::Event(Event::TileContextMenu(TileContextMenu {
                        id,
                        x: cx / self.dpr,
                        y: cy / self.dpr,
                        kind,
                        link_url: link,
                        src_url: src,
                        selection,
                    })));
                }
            }
            Internal::Snapshot { key, png, done } => {
                let url = format!("starlight://snapshot/{key}.png");
                self.shared.resources.put_snapshot(key, png);
                done(Ok(SnapshotHandle { url }));
            }
            Internal::Favicon { id, png } => {
                if let Some(t) = self.tiles.get_mut(&id) {
                    t.favicon_seq += 1;
                    let key = format!("{id}/{}", t.favicon_seq);
                    let url = format!("starlight://favicon/{key}.png");
                    self.shared.resources.put_favicon(key, png);
                    out.push(HostNotice::Event(Event::TileFavicon(sl_ipc::TileUrl { id, url })));
                }
            }
            Internal::HelperController { key, result } => self.on_helper_controller(key, result),
            Internal::HelperIdle { key } => self.on_helper_idle(key),
            Internal::Blocked { id } => {
                if self.tiles.contains_key(&id) {
                    self.blocked_dirty.insert(id);
                }
            }
            Internal::Permission { id, args, deferral, kind, origin } => {
                if !self.tiles.contains_key(&id) {
                    deny_and_complete(&args, &deferral);
                    return;
                }
                self.next_request += 1;
                let request_id = self.next_request;
                self.permissions.insert(request_id, PendingPermission { tile: id.clone(), args, deferral });
                out.push(HostNotice::Event(Event::TilePermission(TilePermission { id, request_id, kind, origin })));
            }
        }
    }

    fn on_tile_controller(
        &mut self,
        id: TileId,
        generation: u64,
        result: windows::core::Result<ICoreWebView2CompositionController>,
    ) {
        let current = self.tiles.get(&id).is_some_and(|t| t.generation == generation && t.live.is_none());
        match result {
            Ok(cc) if !current => {
                // Destroyed (or recreated) while being created.
                if let Ok(l) = Live::from_composition(cc) {
                    l.close();
                }
            }
            Ok(cc) => {
                if let Err(e) = self.setup_tile(&id, cc) {
                    tracing::error!(tile = %id, "no se pudo preparar la tarjeta: {e}");
                    self.fail_tile(&id, "setupFailed");
                }
            }
            Err(e) if current => {
                tracing::error!(tile = %id, "no se pudo crear la tarjeta: {e}");
                self.fail_tile(&id, "createFailed");
            }
            Err(_) => {}
        }
    }

    fn fail_tile(&mut self, id: &str, reason: &str) {
        if let Some(t) = self.tiles.get_mut(id) {
            t.failed = true;
        }
        self.shared.emit(Event::TileCrashed(sl_ipc::TileCrashed { id: id.to_owned(), reason: reason.to_owned() }));
    }

    fn setup_tile(&mut self, id: &str, cc: ICoreWebView2CompositionController) -> Result<()> {
        let live = Live::from_composition(cc)?;
        match self.configure_tile(id, &live) {
            Ok(()) => {
                if let Some(t) = self.tiles.get_mut(id) {
                    t.live = Some(live);
                }
                self.comp.commit()?;
                tracing::info!(tile = %id, "tarjeta lista");
                Ok(())
            }
            Err(e) => {
                live.close(); // never leak a half-configured controller
                Err(e)
            }
        }
    }

    fn configure_tile(&mut self, id: &str, live: &Live) -> Result<()> {
        let shared = self.shared.clone();
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        unsafe {
            live.cc.SetRootVisualTarget(&t.visual.content)?;
            let settings = live.wv.Settings()?;
            // Remote pages get NO bridge at all.
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetAreDevToolsEnabled(true)?;
            settings.SetIsStatusBarEnabled(true)?;
        }
        live.set_dpr(self.dpr)?;
        live.set_bounds(t.bounds.0, t.bounds.1)?;
        t.shown = t.wants_visible();
        unsafe { live.ctrl.SetIsVisible(t.shown)? };
        let ctx = tile_events::TileCtx::new(shared, id, t.generation, t.opts.profile_id.clone(), t.opts.private);
        tile_events::register(live, &ctx, &self.env)?;
        if let Some(m) = t.muted
            && let Ok(wv8) = live.wv.cast::<ICoreWebView2_8>()
        {
            unsafe { wv8.SetIsMuted(m)? };
        }
        if let Some(z) = t.zoom {
            unsafe { live.ctrl.SetZoomFactor(z)? };
        }
        let url = t.opts.url.clone();
        let focus = std::mem::take(&mut t.want_focus);
        unsafe {
            if let Err(e) = live.wv.Navigate(&HSTRING::from(url.as_str())) {
                tracing::warn!(tile = %id, %url, "Navigate falló: {e}");
            }
            if focus {
                live.ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
            }
        }
        Ok(())
    }

    fn start_tile_controller(&self, id: &str, generation: u64, opts: &TileOpts) -> Result<()> {
        let s = self.shared.clone();
        let tid = id.to_owned();
        let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |hr, cc| {
            s.push(Internal::TileController {
                id: tid,
                generation,
                result: hr.and_then(|_| cc.ok_or(E_POINTER.into())),
            });
            Ok(())
        }));
        let profile = crate::policy::profile_name(opts.profile_id.as_deref()).map_err(EngineError::bad_params)?;
        unsafe {
            if profile.is_none() && !opts.private {
                self.env3.CreateCoreWebView2CompositionController(self.hwnd, &handler)?;
            } else {
                let env10: ICoreWebView2Environment10 =
                    self.env.cast().map_err(|_| EngineError::unsupported("perfiles (ICoreWebView2Environment10)"))?;
                let o = env10.CreateCoreWebView2ControllerOptions()?;
                o.SetProfileName(&HSTRING::from(profile.unwrap_or_else(|| "Default".into())))?;
                o.SetIsInPrivateModeEnabled(opts.private)?;
                env10.CreateCoreWebView2CompositionControllerWithOptions(self.hwnd, &o, &handler)?;
            }
        }
        Ok(())
    }

    fn tile(&self, id: &str) -> Result<&Tile> {
        self.tiles.get(id).ok_or_else(|| EngineError::not_found(id))
    }

    fn live(&self, id: &str) -> Result<&Live> {
        let t = self.tile(id)?;
        t.live.as_ref().ok_or_else(|| EngineError::not_ready(id))
    }

    /// Recomputes the attached, z-ordered set of tile visuals.
    fn restack(&mut self, frame_order: &[TileId]) -> Result<()> {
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
            let visuals: Vec<_> = order.iter().filter_map(|id| self.tiles.get(id)).map(|t| &t.visual.container).collect();
            self.comp.restack_tiles(&visuals)?;
            self.stack = order;
        }
        Ok(())
    }

    fn reapply_current(&mut self) -> Result<()> {
        let order: Vec<TileId> = self.stack.iter().cloned().chain(self.tiles.keys().cloned()).collect();
        let mut seen = std::collections::HashSet::new();
        let order: Vec<TileId> = order.into_iter().filter(|i| seen.insert(i.clone())).collect();
        for t in self.tiles.values_mut() {
            t.sync_visibility();
        }
        self.restack(&order)?;
        self.comp.commit()?;
        Ok(())
    }
}

fn automation_provider(cc: &ICoreWebView2CompositionController) -> Option<IUnknown> {
    let cc2: ICoreWebView2CompositionController2 = cc.cast().ok()?;
    unsafe { cc2.AutomationProvider() }.ok()
}

/// Answers a permission request with DENY (used when its tile is gone or the
/// engine shuts down): the state is set before `Complete`, so WebView2 never
/// falls back to its default behaviour.
fn deny_and_complete(args: &ICoreWebView2PermissionRequestedEventArgs, deferral: &ICoreWebView2Deferral) {
    unsafe {
        let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
        let _ = deferral.Complete();
    }
}

use crate::policy::valid_url;

/// Reads a whole IStream (positioned anywhere) into memory, at most `max` bytes.
pub(crate) fn read_stream(stream: &IStream, max: u64) -> windows::core::Result<Vec<u8>> {
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut stat = Default::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        if stat.cbSize > max {
            return Err(windows::core::Error::new(windows::Win32::Foundation::E_OUTOFMEMORY, "captura demasiado grande"));
        }
        let len = stat.cbSize as usize;
        let mut buf = vec![0u8; len];
        let mut read_total = 0usize;
        while read_total < len {
            let mut n = 0u32;
            let want = (len - read_total) as u32;
            stream.Read(buf[read_total..].as_mut_ptr().cast(), want, Some(&mut n)).ok()?;
            if n == 0 || n > want {
                break;
            }
            read_total += n as usize;
        }
        buf.truncate(read_total);
        Ok(buf)
    }
}

impl TileEngine for Wv2Engine {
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
        crate::policy::profile_name(opts.profile_id.as_deref()).map_err(EngineError::bad_params)?;
        self.next_generation += 1;
        let generation = self.next_generation;
        let visual = TileVisual::new(&self.comp)?;
        self.start_tile_controller(&id, generation, &opts)?;
        tracing::info!(tile = %id, url = %opts.url, "creando tarjeta");
        self.tiles.insert(id, Tile::new(opts, generation, visual));
        Ok(())
    }

    fn navigate(&mut self, id: &str, nav: Nav) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        let Some(live) = &t.live else {
            // Not ready: only a URL can be queued (it replaces the initial one).
            return match nav {
                Nav::Url { url } if valid_url(&url) => {
                    t.opts.url = url;
                    Ok(())
                }
                Nav::Url { .. } => Err(EngineError::bad_params("URL no permitida (solo http/https)")),
                Nav::Action(_) => Err(EngineError::not_ready(id)),
            };
        };
        unsafe {
            match nav {
                Nav::Url { url } => {
                    if !valid_url(&url) {
                        return Err(EngineError::bad_params("URL no permitida (solo http/https)"));
                    }
                    live.wv.Navigate(&HSTRING::from(url.as_str()))?
                }
                Nav::Action(NavAction::Back) => live.wv.GoBack()?,
                Nav::Action(NavAction::Forward) => live.wv.GoForward()?,
                Nav::Action(NavAction::Reload) => live.wv.Reload()?,
                Nav::Action(NavAction::Stop) => live.wv.Stop()?,
            }
        }
        Ok(())
    }

    fn apply_frame(&mut self, frame: &[TileGeometry]) -> Result<()> {
        let now = Instant::now();
        let dpr = self.dpr;
        let mut order = Vec::with_capacity(frame.len());
        let mut in_frame = std::collections::HashSet::with_capacity(frame.len());
        for g in frame {
            // Invalid geometry never reaches DirectComposition (the tile is hidden),
            // and a duplicated id only counts once (it would corrupt the visual tree).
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
                && t.live.is_some()
                && t.anim_until.is_none()
                && t.geom.as_ref().is_some_and(|old| old.rect != g.rect && old.visible);
            let r = match self.focus_anim.take() {
                Some((_, duration, _)) if animate => {
                    tracing::info!(tile = %g.id, ms = duration.as_millis() as u64, "animación de foco (IDCompositionAnimation)");
                    t.animate_to(g.clone(), dpr, self.comp.device(), duration, now)
                }
                other => {
                    self.focus_anim = other;
                    t.apply_geometry(g.clone(), dpr, now)
                }
            };
            if let Err(e) = r {
                tracing::warn!(tile = %g.id, "no se pudo aplicar la geometría: {e}");
            }
            in_frame.insert(g.id.clone());
            order.push(g.id.clone());
        }
        // A frame carries every web tile: the ones missing are hidden.
        for (id, t) in self.tiles.iter_mut() {
            if !in_frame.contains(id)
                && let Some(g) = &mut t.geom
            {
                g.visible = false;
            }
            t.sync_visibility();
        }
        self.restack(&order)?;
        self.comp.commit()?;
        Ok(())
    }

    fn resize(&mut self, id: &str, size: Size) -> Result<()> {
        let dpr = self.dpr;
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.set_bounds((size.w.max(1), size.h.max(1)), Instant::now())?;
        t.refresh_placement(dpr)?;
        self.comp.commit()?;
        Ok(())
    }

    fn send_input(&mut self, id: &str, input: InputEvent) -> Result<()> {
        let t = self.tile(id)?;
        if let Some(live) = &t.live {
            input::forward(&self.env3, &live.cc, &t.place, input)?;
        }
        Ok(())
    }

    fn focus(&mut self, id: &str) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        match &t.live {
            Some(l) => unsafe { l.ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)? },
            None => t.want_focus = true,
        }
        Ok(())
    }

    fn snapshot(&mut self, id: &str, done: Completion<SnapshotHandle>) -> Result<()> {
        let wv = self.live(id)?.wv.clone();
        let stream = unsafe { SHCreateMemStream(None) }
            .ok_or_else(|| EngineError::new(codes::INTERNAL, "SHCreateMemStream devolvió NULL"))?;
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.snapshot_seq += 1;
        let key = format!("{id}/{}", t.snapshot_seq);
        let (s, tile, generation) = (self.shared.clone(), id.to_owned(), t.generation);
        let st = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
            match hr.and_then(|_| read_stream(&st, MAX_SNAPSHOT)) {
                // Stored only after `process` re-checks the tile generation.
                Ok(png) => s.push(Internal::FromTile {
                    id: tile,
                    generation,
                    item: Box::new(Internal::Snapshot { key, png, done }),
                }),
                Err(e) => done(Err(EngineError::from(e))),
            }
            Ok(())
        }));
        unsafe { wv.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler)? };
        Ok(())
    }

    fn set_muted(&mut self, id: &str, muted: bool) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.muted = Some(muted);
        if let Some(l) = &t.live {
            let wv8: ICoreWebView2_8 = l.wv.cast().map_err(|_| EngineError::unsupported("IsMuted"))?;
            unsafe { wv8.SetIsMuted(muted)? };
        }
        Ok(())
    }

    fn set_zoom(&mut self, id: &str, factor: f64) -> Result<()> {
        if !(factor.is_finite() && (0.25..=5.0).contains(&factor)) {
            return Err(EngineError::new(codes::BAD_PARAMS, "el zoom debe estar entre 0.25 y 5"));
        }
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.zoom = Some(factor);
        if let Some(l) = &t.live {
            unsafe { l.ctrl.SetZoomFactor(factor)? };
        }
        Ok(())
    }

    fn find(&mut self, id: &str, q: FindQuery, done: Completion<FindResult>) -> Result<()> {
        let live = self.live(id)?;
        let wv28: ICoreWebView2_28 = live.wv.cast().map_err(|_| EngineError::unsupported("Buscar en la página"))?;
        let find = unsafe { wv28.Find()? };
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        unsafe {
            if q.query.is_empty() {
                find.Stop()?;
                t.find_term = None;
                done(Ok(FindResult { matches: 0 }));
                return Ok(());
            }
            let same = t.find_term.as_ref().is_some_and(|(term, case)| *term == q.query && *case == q.match_case);
            if same {
                if q.forward { find.FindNext()? } else { find.FindPrevious()? }
                let matches = util::get(|p| find.MatchCount(p))?;
                done(Ok(FindResult { matches }));
                return Ok(());
            }
            let env15: ICoreWebView2Environment15 =
                self.env.cast().map_err(|_| EngineError::unsupported("Buscar en la página"))?;
            let opts = env15.CreateFindOptions()?;
            opts.SetFindTerm(&HSTRING::from(q.query.as_str()))?;
            opts.SetIsCaseSensitive(q.match_case)?;
            opts.SetShouldHighlightAllMatches(true)?;
            opts.SetSuppressDefaultFindDialog(true)?;
            let term = (q.query, q.match_case);
            let f2 = find.clone();
            let handler = FindStartCompletedHandler::create(Box::new(move |hr| {
                let r = hr.and_then(|_| util::get(|p| f2.MatchCount(p))).map(|matches| FindResult { matches });
                done(r.map_err(EngineError::from));
                Ok(())
            }));
            find.Start(&opts, &handler)?;
            // Only remembered once the new search really started.
            t.find_term = Some(term);
        }
        Ok(())
    }

    fn print(&mut self, id: &str) -> Result<()> {
        let live = self.live(id)?;
        let wv16: ICoreWebView2_16 = live.wv.cast().map_err(|_| EngineError::unsupported("Imprimir"))?;
        unsafe { wv16.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER)? };
        Ok(())
    }

    fn devtools(&mut self, id: &str) -> Result<()> {
        let live = self.live(id)?;
        unsafe { live.wv.OpenDevToolsWindow()? };
        Ok(())
    }

    fn suspend(&mut self, id: &str) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.suspended = true;
        t.sync_visibility(); // TrySuspend requires IsVisible = false
        if let Some(l) = &t.live {
            let wv3: ICoreWebView2_3 = l.wv.cast().map_err(|_| EngineError::unsupported("TrySuspend"))?;
            let tid = id.to_owned();
            let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, ok| {
                tracing::info!(tile = %tid, ok, ?hr, "TrySuspend");
                Ok(())
            }));
            unsafe { wv3.TrySuspend(&handler)? };
        }
        self.reapply_current()
    }

    fn resume(&mut self, id: &str) -> Result<()> {
        let t = self.tiles.get_mut(id).ok_or_else(|| EngineError::not_found(id))?;
        t.suspended = false;
        if let Some(l) = &t.live
            && let Ok(wv3) = l.wv.cast::<ICoreWebView2_3>()
        {
            unsafe { wv3.Resume()? };
        }
        self.reapply_current()
    }

    fn destroy(&mut self, id: &str) -> Result<()> {
        let t = self.tiles.remove(id).ok_or_else(|| EngineError::not_found(id))?;
        if let Some(l) = &t.live {
            l.close();
        }
        self.shared.resources.drop_snapshots(id);
        if let Some(b) = &self.shared.blocker {
            b.stats().remove_tile(id);
        }
        self.blocked_dirty.remove(id);
        let pending: Vec<u64> = self.permissions.iter().filter(|(_, p)| p.tile == id).map(|(k, _)| *k).collect();
        for k in pending {
            if let Some(p) = self.permissions.remove(&k) {
                deny_and_complete(&p.args, &p.deferral);
            }
        }
        self.stack.retain(|s| s != id);
        let visuals: Vec<_> =
            self.stack.iter().filter_map(|i| self.tiles.get(i)).map(|t| &t.visual.container).collect();
        self.comp.restack_tiles(&visuals)?;
        self.comp.commit()?;
        tracing::info!(tile = %id, "tarjeta destruida");
        Ok(())
    }

    fn hit_test(&self, x: f64, y: f64) -> Option<TileId> {
        self.stack.iter().rev().find(|id| self.tiles.get(*id).is_some_and(|t| t.place.contains(x, y))).cloned()
    }
}

impl Wv2Engine {
    /// Plays / pauses every `<audio>`/`<video>` of a tile (`sl.browser.audio.control`). The
    /// script is a constant: nothing from the page or the widget is interpolated.
    pub fn media_command(&self, id: &str, play: bool) -> Result<()> {
        let live = self.live(id)?;
        let js = if play {
            "document.querySelectorAll('audio,video').forEach(m=>{try{m.play()}catch(_){}})"
        } else {
            "document.querySelectorAll('audio,video').forEach(m=>{try{m.pause()}catch(_){}})"
        };
        unsafe { live.wv.ExecuteScript(&HSTRING::from(js), None)? };
        Ok(())
    }

    /// Tile that owns a pending permission request.
    pub fn permission_tile(&self, request_id: u64) -> Option<&str> {
        self.permissions.get(&request_id).map(|p| p.tile.as_str())
    }

    /// Answers a `tile.permission` request. With `tile`, the request must belong
    /// to that tile (`tile.permissionResponse.id`).
    pub fn permission_response(&mut self, tile: Option<&str>, request_id: u64, decision: PermissionDecision) -> Result<()> {
        if tile.is_some_and(|t| self.permission_tile(request_id) != Some(t)) {
            return Err(EngineError::new(codes::NOT_FOUND, "no hay una petición de permiso así para esa tarjeta"));
        }
        let p = self
            .permissions
            .remove(&request_id)
            .ok_or_else(|| EngineError::new(codes::NOT_FOUND, "no hay una petición de permiso pendiente con ese id"))?;
        let state = match decision {
            PermissionDecision::Allow => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
            PermissionDecision::Deny => COREWEBVIEW2_PERMISSION_STATE_DENY,
            PermissionDecision::Default => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
        };
        // Complete the deferral even if SetState fails: a deferral left open
        // hangs the page's permission prompt forever.
        let set = unsafe { p.args.SetState(state) };
        if set.is_err() {
            unsafe {
                let _ = p.args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            }
        }
        let completed = unsafe { p.deferral.Complete() };
        set?;
        completed?;
        Ok(())
    }

    /// The host window moved: WebView2 needs it to place popups (selects, IME).
    pub fn notify_parent_moved(&self) {
        let ui = self.ui.iter().filter_map(|u| u.live.as_ref());
        let tiles = self.tiles.values().filter_map(|t| t.live.as_ref());
        for l in ui.chain(tiles) {
            unsafe {
                let _ = l.ctrl.NotifyParentWindowPositionChanged();
            }
        }
    }

    /// Closes every webview (call before the window is destroyed).
    pub fn shutdown(&mut self) {
        for k in self.permissions.keys().copied().collect::<Vec<_>>() {
            if let Some(p) = self.permissions.remove(&k) {
                deny_and_complete(&p.args, &p.deferral);
            }
        }
        // Requests still queued (not yet pumped) are denied too.
        let queued: Vec<Internal> = self.shared.queue.borrow_mut().drain(..).collect();
        for item in queued {
            let item = match item {
                Internal::FromTile { item, .. } => *item,
                other => other,
            };
            if let Internal::Permission { args, deferral, .. } = item {
                deny_and_complete(&args, &deferral);
            }
        }
        for (_, t) in self.tiles.drain() {
            if let Some(l) = &t.live {
                l.close();
            }
        }
        self.close_helpers();
        for u in self.ui.drain(..) {
            if let Some(l) = &u.live {
                l.close();
            }
        }
        let _ = self.comp.restack_tiles(&[]);
        let _ = self.comp.commit();
    }

    /// Client rect as a RECT (physical px).
    pub fn client_rect(&self) -> RECT {
        RECT { left: 0, top: 0, right: self.client.0 as i32, bottom: self.client.1 as i32 }
    }
}

impl crate::host::HostEngine for Wv2Engine {
    fn dpr(&self) -> f64 {
        Wv2Engine::dpr(self)
    }
    fn create_ui(&mut self) -> Result<()> {
        Wv2Engine::create_ui(self)
    }
    fn post_to_ui(&self, layer: UiLayer, json: &str) -> Result<()> {
        Wv2Engine::post_to_ui(self, layer, json)
    }
    fn focus_ui(&self, layer: UiLayer) -> Result<()> {
        Wv2Engine::focus_ui(self, layer)
    }
    fn set_focus_mode(&mut self, on: bool, animate: Option<(TileId, Duration)>) {
        Wv2Engine::set_focus_mode(self, on, animate)
    }
    fn focus_mode(&self) -> bool {
        Wv2Engine::focus_mode(self)
    }
    fn set_reserved_keys(&self, combos: Vec<crate::keys::Combo>) {
        Wv2Engine::set_reserved_keys(self, combos)
    }
    fn reserved_keys(&self) -> Vec<crate::keys::Combo> {
        Wv2Engine::reserved_keys(self)
    }
    fn media_command(&self, id: &str, play: bool) -> Result<()> {
        Wv2Engine::media_command(self, id, play)
    }
    fn permission_tile(&self, request_id: u64) -> Option<&str> {
        Wv2Engine::permission_tile(self, request_id)
    }
    fn permission_response(&mut self, tile: Option<&str>, request_id: u64, decision: PermissionDecision) -> Result<()> {
        Wv2Engine::permission_response(self, tile, request_id, decision)
    }
    fn profile_op(&mut self, profile_id: Option<&str>, private: bool, op: ProfileOp) {
        Wv2Engine::profile_op(self, profile_id, private, op)
    }
    fn pump(&mut self) -> Vec<HostNotice> {
        Wv2Engine::pump(self)
    }
    fn tick(&mut self) -> Result<()> {
        Wv2Engine::tick(self)
    }
    fn animating(&self) -> bool {
        Wv2Engine::animating(self)
    }
    fn blocked_counts_pending(&self) -> bool {
        Wv2Engine::blocked_counts_pending(self)
    }
    fn flush_blocked_counts(&mut self) -> Vec<HostNotice> {
        Wv2Engine::flush_blocked_counts(self)
    }
    fn shutdown(&mut self) {
        Wv2Engine::shutdown(self)
    }
}
