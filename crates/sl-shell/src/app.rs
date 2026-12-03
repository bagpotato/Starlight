//! Application state and the window procedure.
//!
//! Re-entrancy: the app lives in a thread-local `RefCell`. WebView2 callbacks
//! never touch it (they queue work and post `WM_APP_WAKE`). If a Win32 call made
//! while the app is borrowed sends a message synchronously, the wndproc falls
//! back to `DefWindowProc` (and re-posts what must not be lost).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use sl_engine::composition::Compositor;
use sl_engine::keys::{Mods, reserved_combo};
use sl_engine::webview2_composition::{DragOp, EngineConfig, HostNotice, InputTarget, Wv2Engine};
use sl_engine::{InputEvent, TileEngine};
use sl_ipc::{Event, ShellKeys, UiLayer};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::UI::Accessibility::UiaRootObjectId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::adblock_host::{self, AdblockPrefs};
use crate::bridge::{self, Bridge, Effect};
use crate::widget_host::WidgetService;
use crate::demo::Demo;
use crate::input::{self, Router, WM_MOUSELEAVE};
use crate::pacing::Pacer;
use crate::store_host::{self, Job, StoreService};
use crate::{drop_target, uia, window};

pub const WM_APP_WAKE: u32 = WM_APP + 1;
pub const WM_APP_RELAYOUT: u32 = WM_APP + 2;
/// The store thread queued results.
pub const WM_APP_STORE: u32 = WM_APP + 3;
/// One vblank (pacing thread).
pub const WM_APP_TICK: u32 = WM_APP + 4;
const EXIT_TIMER_ID: usize = 0xE817;
const SESSION_TIMER_ID: usize = 0x5E55;
/// Flushes throttled `tile.blockedCount` events.
const ADBLOCK_TIMER_ID: usize = 0xAD8C;
/// Session snapshots are written at most once per this interval while things change.
const SESSION_SAVE_MS: u32 = 1000;
const WM_NCMOUSELEAVE: u32 = 0x02A2;
const MK_LBUTTON: u32 = 0x0001;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Work that arrived while the app was borrowed (re-entrant wndproc), run once
    /// the outer handler returns. Bits: see `DEFER_*`.
    static DEFERRED: Cell<u32> = const { Cell::new(0) };
    /// Launch commands forwarded by `system_integration` (command line / second instance),
    /// emitted as `shell.launch` on the next pump (the handler runs inside another window
    /// procedure, possibly while the app is borrowed).
    static LAUNCHES: RefCell<Vec<sl_ipc::ShellLaunch>> = const { RefCell::new(Vec::new()) };
}

/// Installs the consumer of forwarded launch commands (after `App::install`).
pub fn install_launch_handler(hwnd: HWND) {
    let raw = hwnd.0 as isize;
    crate::system_integration::set_command_handler(move |cmd| {
        use crate::system_integration::LaunchCommand as L;
        let launch = match cmd {
            L::OpenUrl(url) => sl_ipc::ShellLaunch::OpenUrl { url },
            L::NewCard => sl_ipc::ShellLaunch::NewCard,
            L::PrivateSpace => sl_ipc::ShellLaunch::PrivateSpace,
        };
        LAUNCHES.with(|l| {
            let mut l = l.borrow_mut();
            if l.len() < 64 {
                l.push(launch);
            }
        });
        wake(HWND(raw as *mut _));
    });
}

const DEFER_WAKE: u32 = 1;
const DEFER_STORE: u32 = 2;
const DEFER_TICK: u32 = 4;
const DEFER_RELAYOUT: u32 = 8;
const DEFER_CAPTURE: u32 = 16;
const DEFER_DESTROY: u32 = 32;

/// Posts a wake-up so queued engine/bridge work is processed. Returns whether
/// the message was posted.
pub fn wake(hwnd: HWND) -> bool {
    unsafe { PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Runs `f` on the app unless it is already borrowed (re-entrant call).
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub struct Flags {
    pub dev: bool,
    pub demo: bool,
    pub demo_focus: bool,
    pub exit_after_secs: Option<u64>,
}

pub struct App {
    hwnd: HWND,
    engine: Wv2Engine,
    router: Router,
    bridge: Bridge,
    demo: Option<Demo>,
    client: (u32, u32),
    started: Instant,
    pacer: Pacer,
    /// Current OLE drag target and its data object.
    drag: Option<(InputTarget, IDataObject)>,
    /// The mouse is over the UI's maximize button (non-client `HTMAXBUTTON`).
    nc_hover: Option<InputTarget>,
    session_enabled: bool,
    session_timer: bool,
    adblock_timer: bool,
    /// Background work (ad-block list updates, widget `net.fetch`).
    rt: Option<tokio::runtime::Runtime>,
    /// `shutdown` already ran (WM_DESTROY or Drop).
    shut_down: bool,
}

/// Opens the database (and reads the ad-block preferences before the worker owns it).
fn open_store(hwnd: HWND) -> (Option<StoreService>, AdblockPrefs) {
    let Some(path) = store_host::default_db_path() else {
        tracing::error!("no se encontró la carpeta de datos locales: sin base de datos");
        return (None, AdblockPrefs::default());
    };
    match sl_core::Store::open(&path) {
        Ok(store) => {
            tracing::info!(db = %path.display(), "base de datos abierta");
            // Profiles deleted last time: wipe their WebView2 data before the browser process
            // (created right after this) can hold the folders open.
            if let Ok(udf) = sl_engine::webview2_composition::env::user_data_folder() {
                store_host::sweep_profile_wipes(&store, &udf);
            }
            let prefs = AdblockPrefs::read(&store);
            let raw = hwnd.0 as isize;
            let svc = StoreService::start(
                store,
                Box::new(move || unsafe {
                    let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_APP_STORE, WPARAM(0), LPARAM(0));
                }),
            );
            (Some(svc), prefs)
        }
        Err(e) => {
            tracing::error!(db = %path.display(), "no se pudo abrir la base de datos: {e}");
            (None, AdblockPrefs::default())
        }
    }
}

impl App {
    pub fn new(hwnd: HWND, flags: &Flags) -> anyhow::Result<Self> {
        let comp = Rc::new(Compositor::new(hwnd)?);
        tracing::info!("D3D11 + DirectComposition listos (3 capas)");
        let client = window::client_size(hwnd);
        let dpr = window::dpr(hwnd);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("sl-rt")
            .enable_all()
            .build()?;
        let data_dir = store_host::data_dir();
        let (store, prefs) = open_store(hwnd);
        let blocker = adblock_host::start(rt.handle(), data_dir.clone(), &prefs);
        let widgets = store.as_ref().map(|s| {
            let raw = hwnd.0 as isize;
            WidgetService::start(
                s.shared(),
                store_host::Roots::from_data_dir().widgets,
                data_dir.clone(),
                rt.handle().clone(),
                raw,
                Arc::new(move || unsafe {
                    let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_APP_STORE, WPARAM(0), LPARAM(0));
                }),
            )
        });
        let cfg = EngineConfig {
            hwnd,
            dev: flags.dev,
            wake: Box::new(move || wake(hwnd)),
            blocker: Some(blocker.clone()),
            widgets: widgets.as_ref().map(|w| w.resources.clone()),
        };
        let mut engine = Wv2Engine::new(cfg, comp, dpr, client)?;
        engine.create_ui()?;

        // The demo must not overwrite the user's session.
        let session_enabled = store.is_some() && !flags.demo;
        if session_enabled && let Some(s) = &store {
            s.send(Job::SessionRestore);
        }
        let demo = flags.demo.then(|| Demo::start(&mut engine, flags.demo_focus));
        let pacer = Pacer::start(hwnd, WM_APP_TICK);
        pacer.set_active(demo.is_some());
        drop_target::register(hwnd);

        if let Some(secs) = flags.exit_after_secs {
            tracing::info!(secs, "STARLIGHT_EXIT_AFTER: la ventana se cerrará sola");
            unsafe { SetTimer(Some(hwnd), EXIT_TIMER_ID, (secs * 1000) as u32, None) };
        }
        // Debug builds only: `STARLIGHT_INSTALL_WIDGETS=<path>;<path>` installs packages at
        // start through the normal `widgets.install` path (same checks; automation/tests).
        if cfg!(debug_assertions)
            && let (Some(w), Some(list)) = (&widgets, std::env::var_os("STARLIGHT_INSTALL_WIDGETS"))
        {
            for (n, p) in std::env::split_paths(&list).enumerate() {
                let source = if p.is_dir() { sl_ipc::WidgetInstallSource::Folder } else { sl_ipc::WidgetInstallSource::Slw };
                tracing::info!(path = %p.display(), "STARLIGHT_INSTALL_WIDGETS");
                let m = sl_ipc::Method::WidgetsInstall(sl_ipc::WidgetInstallParams {
                    source,
                    path: Some(p.to_string_lossy().into_owned()),
                });
                // Reply ids no UI call uses: the base ignores unknown results.
                w.call(UiLayer::Base, u64::MAX - n as u64, m);
            }
        }
        // Debug builds only: `STARLIGHT_INSTALL_EXTENSIONS=<folder>;<folder>` loads unpacked
        // extensions into the default profile at start through the normal `extensions.install`
        // path (same validation and copy; automation/tests).
        if cfg!(debug_assertions)
            && let (Some(s), Some(list)) = (&store, std::env::var_os("STARLIGHT_INSTALL_EXTENSIONS"))
        {
            for (n, p) in std::env::split_paths(&list).enumerate() {
                tracing::info!(path = %p.display(), "STARLIGHT_INSTALL_EXTENSIONS");
                s.send(Job::ExtensionPrepare {
                    layer: UiLayer::Base,
                    id: u64::MAX - 1000 - n as u64,
                    profile: sl_core::DEFAULT_PROFILE_ID.to_owned(),
                    path: p.to_string_lossy().into_owned(),
                });
            }
        }
        let mut bridge = Bridge::new(flags.demo, store);
        bridge.widgets = widgets;
        bridge.blocker = Some(blocker);
        Ok(Self {
            hwnd,
            engine,
            router: Router::default(),
            bridge,
            demo,
            client,
            started: Instant::now(),
            pacer,
            drag: None,
            nc_hover: None,
            session_enabled,
            session_timer: false,
            adblock_timer: false,
            rt: Some(rt),
            shut_down: false,
        })
    }

    pub fn install(app: App) {
        APP.with(|a| *a.borrow_mut() = Some(app));
    }

    pub fn uninstall() {
        // Take it out first so Drop runs without the RefCell borrowed.
        let app = APP.with(|a| a.borrow_mut().take());
        drop(app);
    }

    fn pump(&mut self) {
        for launch in LAUNCHES.with(|l| std::mem::take(&mut *l.borrow_mut())) {
            tracing::info!(?launch, "arranque reenviado");
            self.bridge.broadcast(&self.engine, Event::ShellLaunch(launch));
        }
        let notices = self.engine.pump();
        for n in notices {
            match n {
                HostNotice::Event(e) => {
                    if let Event::TileFocusChanged(sl_ipc::TileFocusChanged { id: Some(id) }) = &e {
                        self.router.note_focus(InputTarget::Tile(id.clone()));
                    }
                    self.bridge.on_event(&mut self.engine, e)
                }
                HostNotice::UiMessage { layer, json } => {
                    let effect = self.bridge.on_ui_message(self.hwnd, &mut self.engine, &mut self.router, layer, &json);
                    if let Effect::StartDrag = effect {
                        bridge::start_window_drag(self.hwnd, &mut self.engine, &mut self.router);
                    }
                }
                HostNotice::CursorChanged(t) => {
                    if self.router.hover() == Some(&t) {
                        input::apply_cursor(&self.engine, &t);
                    }
                }
                HostNotice::Navigated { id, url, title, success } => self.bridge.on_navigated(&id, url, title, success),
                HostNotice::TileLostFocus(id) => self.router.note_lost_focus(&id),
            }
        }
        self.after_work();
    }

    fn pump_store(&mut self) {
        let done = self.bridge.store.as_ref().map(StoreService::drain).unwrap_or_default();
        for d in done {
            self.bridge.on_store_done(self.hwnd, &mut self.engine, d);
        }
        let done = self.bridge.widgets.as_ref().map(WidgetService::drain).unwrap_or_default();
        for d in done {
            self.bridge.on_widget_done(&mut self.engine, d);
        }
        self.after_work();
    }

    /// Throttled `tile.blockedCount`: the engine keeps the latest counts; flush them later.
    fn flush_blocked_counts(&mut self) {
        for n in self.engine.flush_blocked_counts() {
            if let HostNotice::Event(e) = n {
                self.bridge.on_event(&mut self.engine, e);
            }
        }
    }

    /// Flush replies, (re)arm the session save, ticking and the UIA model.
    fn after_work(&mut self) {
        self.bridge.flush_outbox(&self.engine);
        if self.engine.blocked_counts_pending() && !self.adblock_timer {
            self.adblock_timer = true;
            let ms = sl_engine::webview2_composition::BLOCKED_COUNT_INTERVAL.as_millis() as u32;
            unsafe { SetTimer(Some(self.hwnd), ADBLOCK_TIMER_ID, ms, None) };
        }
        if self.bridge.take_session_dirty() && self.session_enabled && !self.session_timer {
            self.session_timer = true;
            unsafe { SetTimer(Some(self.hwnd), SESSION_TIMER_ID, SESSION_SAVE_MS, None) };
        }
        self.update_pacing();
        if uia::in_use() {
            self.refresh_uia();
        }
    }

    fn refresh_uia(&mut self) {
        let children = self.engine.automation_children();
        let overlay = self.router.overlay_regions().iter().map(|r| r.scaled(self.engine.dpr())).collect();
        uia::refresh(self.hwnd, children, self.router.focused(), overlay);
    }

    pub fn automation_provider_for_window(&self, hwnd: HWND) -> Option<windows::core::IUnknown> {
        self.engine.automation_provider_for_window(hwnd)
    }

    fn update_pacing(&self) {
        self.pacer.set_active(self.demo.is_some() || self.engine.animating());
    }

    fn save_session(&mut self) {
        if !self.session_enabled {
            return;
        }
        let (tiles, focused) = self.bridge.session_tiles();
        if let Some(s) = &self.bridge.store {
            s.send(Job::SessionSave { tiles, focused });
        }
    }

    fn tick(&mut self) {
        self.pacer.ack();
        if let Some(d) = &mut self.demo {
            d.tick(&mut self.engine, self.client);
        }
        if let Err(e) = self.engine.tick() {
            tracing::warn!("tick: {e}");
        }
        self.update_pacing();
    }

    fn relayout(&mut self) {
        self.client = window::client_size(self.hwnd);
        let dpr = window::dpr(self.hwnd);
        if let Err(e) = self.engine.set_client(self.client, dpr) {
            tracing::warn!("set_client falló: {e}");
        }
        if let Some(d) = &mut self.demo {
            d.tick(&mut self.engine, self.client);
        }
    }

    fn on_key(&mut self, vk: u32, lp: LPARAM) -> bool {
        let repeat = (lp.0 >> 30) & 1 == 1;
        let down = |k: u16| unsafe { GetKeyState(i32::from(k)) } < 0;
        let mods = Mods { ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), alt: down(VK_MENU.0) };
        if let Some(combo) = reserved_combo(vk, mods, self.engine.focus_mode(), &self.engine.reserved_keys()) {
            if !repeat {
                self.bridge.broadcast(&self.engine, Event::ShellKeys(ShellKeys { combo }));
            }
            return true;
        }
        false
    }

    fn screen_to_client(&self, x: i32, y: i32) -> (f64, f64) {
        let mut pt = POINT { x, y };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut pt);
        }
        (f64::from(pt.x), f64::from(pt.y))
    }

    fn send_mouse(&mut self, target: &InputTarget, kind: u32, keys: u32, x: f64, y: f64) {
        let ev = InputEvent::Mouse { kind, virtual_keys: keys, mouse_data: 0, x, y };
        let r = match target {
            InputTarget::Ui(l) => self.engine.send_ui_input(*l, ev),
            InputTarget::Tile(id) => self.engine.send_input(id, ev),
        };
        if let Err(e) = r {
            tracing::debug!(?target, "entrada no cliente: {e}");
        }
    }

    /// Mouse on the UI's maximize button arrives as non-client messages
    /// (`HTMAXBUTTON`, Snap Layouts); the UI still needs hover/press/click.
    fn on_nc_max_button(&mut self, msg: u32, lp: LPARAM) {
        let (x, y) = self.screen_to_client((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
        let target = self.router.target_at(&self.engine, x, y);
        if self.nc_hover.is_none() {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        self.nc_hover = Some(target.clone());
        let (kind, keys) = match msg {
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => (WM_LBUTTONDOWN, MK_LBUTTON),
            WM_NCLBUTTONUP => (WM_LBUTTONUP, 0),
            _ => (WM_MOUSEMOVE, 0),
        };
        self.send_mouse(&target, kind, keys, x, y);
    }

    fn end_nc_hover(&mut self) {
        if let Some(t) = self.nc_hover.take() {
            self.send_mouse(&t, WM_MOUSELEAVE, 0, 0.0, 0.0);
        }
    }

    /// One OLE drag step (from the window's `IDropTarget`), routed by hit test to
    /// the webview under the cursor; switching targets sends Leave + Enter.
    pub fn drag(&mut self, op: DragOp, data: Option<&IDataObject>, keys: u32, screen: (i32, i32), effect: &mut u32) {
        let (x, y) = self.screen_to_client(screen.0, screen.1);
        let run = |engine: &Wv2Engine, t: &InputTarget, op: DragOp, d: Option<&IDataObject>, e: &mut u32| {
            if let Err(err) = engine.drag(t, op, d, keys, x, y, e) {
                tracing::debug!(?t, ?op, "arrastre: {err}");
                *e = 0;
            }
        };
        match op {
            DragOp::Enter => {
                let t = self.router.target_at(&self.engine, x, y);
                if let Some(d) = data {
                    run(&self.engine, &t, DragOp::Enter, Some(d), effect);
                    self.drag = Some((t, d.clone()));
                }
            }
            DragOp::Over => match self.drag.take() {
                Some((cur, d)) => {
                    let t = self.router.target_at(&self.engine, x, y);
                    if t != cur {
                        run(&self.engine, &cur, DragOp::Leave, None, &mut 0);
                        run(&self.engine, &t, DragOp::Enter, Some(&d), effect);
                    } else {
                        run(&self.engine, &t, DragOp::Over, None, effect);
                    }
                    self.drag = Some((t, d));
                }
                None => *effect = 0,
            },
            DragOp::Leave => {
                if let Some((cur, _)) = self.drag.take() {
                    run(&self.engine, &cur, DragOp::Leave, None, &mut 0);
                }
            }
            DragOp::Drop => {
                let t = self.router.target_at(&self.engine, x, y);
                let d = data.cloned().or_else(|| self.drag.as_ref().map(|(_, d)| d.clone()));
                if let Some((cur, _)) = self.drag.take()
                    && cur != t
                {
                    run(&self.engine, &cur, DragOp::Leave, None, &mut 0);
                    run(&self.engine, &t, DragOp::Enter, d.as_ref(), &mut 0);
                }
                tracing::info!(target = ?t, "archivos soltados");
                run(&self.engine, &t, DragOp::Drop, d.as_ref(), effect);
            }
        }
    }

    /// Returns `Some` when the message was fully handled.
    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let hwnd = self.hwnd;
        match msg {
            WM_APP_WAKE => {
                self.pump();
                Some(LRESULT(0))
            }
            WM_APP_STORE => {
                self.pump_store();
                Some(LRESULT(0))
            }
            WM_APP_TICK => {
                self.tick();
                Some(LRESULT(0))
            }
            WM_APP_RELAYOUT | WM_SIZE => {
                if msg == WM_SIZE && wp.0 as u32 == SIZE_MINIMIZED {
                    return Some(LRESULT(0));
                }
                self.relayout();
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                // lParam is the suggested window rect; never trust a null pointer.
                let ptr = lp.0 as *const RECT;
                if !ptr.is_null() {
                    let r = unsafe { *ptr };
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                // SetWindowPos re-enters with WM_SIZE while we are borrowed.
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_APP_RELAYOUT, WPARAM(0), LPARAM(0));
                }
                Some(LRESULT(0))
            }
            WM_MOVE => {
                self.engine.notify_parent_moved();
                None
            }
            WM_TIMER if wp.0 == SESSION_TIMER_ID => {
                unsafe {
                    let _ = KillTimer(Some(hwnd), SESSION_TIMER_ID);
                }
                self.session_timer = false;
                self.save_session();
                Some(LRESULT(0))
            }
            WM_TIMER if wp.0 == ADBLOCK_TIMER_ID => {
                unsafe {
                    let _ = KillTimer(Some(hwnd), ADBLOCK_TIMER_ID);
                }
                self.adblock_timer = false;
                self.flush_blocked_counts();
                self.after_work();
                Some(LRESULT(0))
            }
            WM_TIMER if wp.0 == EXIT_TIMER_ID => {
                tracing::info!(segundos = self.started.elapsed().as_secs(), "cierre automático");
                unsafe {
                    let _ = KillTimer(Some(hwnd), EXIT_TIMER_ID);
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                Some(LRESULT(0))
            }
            WM_GETOBJECT if lp.0 as i32 == UiaRootObjectId => {
                self.refresh_uia();
                Some(uia::answer(hwnd, wp, lp))
            }
            WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP | WM_NCLBUTTONDBLCLK if wp.0 as u32 == HTMAXBUTTON => {
                self.on_nc_max_button(msg, lp);
                Some(LRESULT(0))
            }
            WM_NCMOUSEMOVE => {
                self.end_nc_hover();
                None
            }
            WM_NCMOUSELEAVE => {
                self.end_nc_hover();
                None
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MBUTTONDBLCLK | WM_XBUTTONDOWN | WM_XBUTTONUP
            | WM_XBUTTONDBLCLK | WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_MOUSELEAVE => {
                self.router.on_mouse(hwnd, &mut self.engine, msg, wp, lp);
                // XBUTTON messages must return TRUE.
                Some(LRESULT(if matches!(msg, WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK) { 1 } else { 0 }))
            }
            WM_POINTERDOWN | WM_POINTERUP | WM_POINTERUPDATE | WM_POINTERENTER | WM_POINTERLEAVE => {
                self.router.on_pointer(hwnd, &mut self.engine, msg, wp, lp).then_some(LRESULT(0))
            }
            WM_CAPTURECHANGED => {
                self.router.on_capture_changed();
                Some(LRESULT(0))
            }
            WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
                self.router.set_cursor(&self.engine);
                Some(LRESULT(1))
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => self.on_key(wp.0 as u32, lp).then_some(LRESULT(0)),
            WM_SETFOCUS => {
                // The window itself got focus: hand it to the last focused webview.
                let target = self.router.focused().cloned().unwrap_or(InputTarget::Ui(UiLayer::Base));
                let r = match &target {
                    InputTarget::Ui(l) => self.engine.focus_ui(*l),
                    InputTarget::Tile(id) => self.engine.focus(id),
                };
                if r.is_err() {
                    let _ = self.engine.focus_ui(UiLayer::Base);
                }
                Some(LRESULT(0))
            }
            WM_POINTERCAPTURECHANGED => {
                self.router.on_pointer_capture_changed((wp.0 & 0xFFFF) as u32);
                None
            }
            WM_DESTROY => {
                self.shutdown();
                unsafe { PostQuitMessage(0) };
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    /// Saves the session, finishes the store and closes every webview. Idempotent:
    /// runs from `WM_DESTROY`, from a deferred (re-entrant) `WM_DESTROY`, or from Drop.
    pub fn shutdown(&mut self) {
        if std::mem::replace(&mut self.shut_down, true) {
            return;
        }
        let hwnd = self.hwnd;
        tracing::info!("cerrando: guardando sesión y liberando webviews");
        if self.session_timer {
            unsafe {
                let _ = KillTimer(Some(hwnd), SESSION_TIMER_ID);
            }
        }
        self.save_session();
        for id in self.bridge.tiles.keys() {
            if let Some(s) = &self.bridge.store {
                s.send(Job::TileClosed { tile: id.clone() });
            }
        }
        if let Some(w) = &mut self.bridge.widgets {
            w.shutdown();
        }
        if let Some(s) = &mut self.bridge.store {
            s.shutdown(); // waits for the final writes
        }
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
        drop_target::revoke(hwnd);
        uia::shutdown(hwnd);
        self.pacer.stop();
        self.engine.shutdown();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Re-entrant message while the app is borrowed: remember it instead of
/// re-posting (re-posting from inside a nested COM/modal loop spins at 100% CPU).
fn defer(msg: u32) {
    let bit = match msg {
        WM_APP_WAKE => DEFER_WAKE,
        WM_APP_STORE => DEFER_STORE,
        WM_APP_TICK => DEFER_TICK,
        WM_SIZE | WM_APP_RELAYOUT => DEFER_RELAYOUT,
        WM_CAPTURECHANGED => DEFER_CAPTURE,
        WM_DESTROY => DEFER_DESTROY,
        _ => return,
    };
    DEFERRED.with(|d| d.set(d.get() | bit));
}

/// Runs what was deferred, once the outermost handler released the app.
fn run_deferred(hwnd: HWND) {
    let bits = DEFERRED.with(|d| d.replace(0));
    if bits == 0 {
        return;
    }
    let post = |m: u32| unsafe {
        let _ = PostMessageW(Some(hwnd), m, WPARAM(0), LPARAM(0));
    };
    if bits & DEFER_WAKE != 0 {
        post(WM_APP_WAKE);
    }
    if bits & DEFER_STORE != 0 {
        post(WM_APP_STORE);
    }
    if bits & DEFER_TICK != 0 {
        post(WM_APP_TICK);
    }
    if bits & DEFER_RELAYOUT != 0 {
        post(WM_APP_RELAYOUT);
    }
    if bits & DEFER_CAPTURE != 0 {
        with_app(|app| app.router.on_capture_changed());
    }
    if bits & DEFER_DESTROY != 0 {
        with_app(App::shutdown);
        unsafe { PostQuitMessage(0) };
    }
}

pub extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => return window::nc_calc_size(hwnd, wp, lp),
        WM_NCHITTEST => return window::nc_hit_test(hwnd, wp, lp),
        WM_ERASEBKGND => return LRESULT(1),
        WM_CREATE => {
            window::apply_backdrop(hwnd);
            return LRESULT(0);
        }
        _ => {}
    }
    let mut outermost = false;
    let handled = APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => {
            outermost = true;
            guard.as_mut().and_then(|app| app.handle(msg, wp, lp))
        }
        Err(_) => {
            if msg == WM_GETOBJECT && lp.0 as i32 == UiaRootObjectId {
                return Some(uia::answer(hwnd, wp, lp));
            }
            defer(msg);
            if msg == WM_DESTROY {
                return Some(LRESULT(0)); // shutdown + quit run once the app is free
            }
            None
        }
    });
    if outermost {
        run_deferred(hwnd);
    }
    if let Some(r) = handled {
        return r;
    }
    if msg == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
