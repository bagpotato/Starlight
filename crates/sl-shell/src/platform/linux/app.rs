//! Application state and main loop on Linux.
//!
//! * `gtk::Application` (`io.github.bagpotato.Starlight`) gives one instance per
//!   session: a second `starlight <url>` forwards its command line over D-Bus to the
//!   running one and exits (`STARLIGHT_MULTI_INSTANCE=1` disables this).
//! * The app lives in a thread-local `RefCell`. Engine / store / widget work arrives
//!   from signal handlers and worker threads as [`schedule`] bits; an idle source
//!   then pumps it outside any borrow.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gio, glib};
use sl_engine::webkitgtk::{EngineConfig, GtkEngine};
use sl_engine::{HostEngine, HostNotice, InputTarget};
use sl_ipc::{Event, UiLayer};

use super::{Router, Window, window};
use crate::Flags;
use crate::adblock_host::{self, AdblockPrefs};
use crate::bridge::{Bridge, Effect};
use crate::demo::Demo;
use crate::launch::{self, LaunchCommand};
use crate::store_host::{self, Job, StoreService};
use crate::widget_host::WidgetService;

pub const APP_ID: &str = "io.github.bagpotato.Starlight";

/// Engine / bridge work is queued.
pub const WAKE: u32 = 1;
/// The store or widget worker queued results.
pub const STORE: u32 = 2;

/// Session snapshots are written at most once per this interval while things change.
const SESSION_SAVE: Duration = Duration::from_millis(1000);

static PENDING: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Launch commands (own command line or forwarded), emitted on the next pump.
    static LAUNCHES: RefCell<Vec<LaunchCommand>> = const { RefCell::new(Vec::new()) };
    /// Error of the last failed start (reported by `run`).
    static START_ERROR: RefCell<Option<anyhow::Error>> = const { RefCell::new(None) };
}

/// Asks the main loop to pump `bits` (callable from any thread; coalesced).
pub fn schedule(bits: u32) {
    if PENDING.fetch_or(bits, Ordering::SeqCst) == 0 {
        glib::idle_add_once(run_pending);
    }
}

enum Slot {
    Ran,
    Busy,
    Gone,
}

fn run_pending() {
    let bits = PENDING.swap(0, Ordering::SeqCst);
    if bits == 0 {
        return;
    }
    let r = APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => match g.as_mut() {
            Some(app) => {
                if bits & STORE != 0 {
                    app.pump_store();
                }
                if bits & WAKE != 0 {
                    app.pump();
                }
                Slot::Ran
            }
            None => Slot::Gone,
        },
        Err(_) => Slot::Busy,
    });
    if let Slot::Busy = r {
        // A nested main loop runs while the app is borrowed: retry soon, not in a tight loop.
        glib::timeout_add_local_once(Duration::from_millis(16), move || schedule(bits));
    }
}

/// Runs `f` on the app unless it is missing or already borrowed.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub struct App {
    win: Window,
    engine: GtkEngine,
    router: Router,
    bridge: Bridge,
    demo: Option<Demo>,
    started: Instant,
    session_enabled: bool,
    session_timer: bool,
    adblock_timer: bool,
    ticking: Rc<Cell<bool>>,
    rt: Option<tokio::runtime::Runtime>,
    shut_down: bool,
}

use std::rc::Rc;

/// Opens the database (and reads the ad-block preferences before the worker owns it).
fn open_store(data_dir: Option<&std::path::Path>) -> (Option<StoreService>, AdblockPrefs) {
    let Some(path) = store_host::default_db_path() else {
        tracing::error!("no se encontró la carpeta de datos del usuario: sin base de datos");
        return (None, AdblockPrefs::default());
    };
    if let Some(parent) = path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        tracing::error!(dir = %parent.display(), "no se pudo crear la carpeta de datos: {e}");
    }
    match sl_core::Store::open(&path) {
        Ok(store) => {
            tracing::info!(db = %path.display(), "base de datos abierta");
            // Profiles deleted last time: wipe their web data before any session opens it.
            if let Some(d) = data_dir {
                store_host::sweep_profile_wipes(&store, &d.join("web"));
            }
            let prefs = AdblockPrefs::read(&store);
            let svc = StoreService::start(store, Box::new(|| schedule(STORE)));
            (Some(svc), prefs)
        }
        Err(e) => {
            tracing::error!(db = %path.display(), "no se pudo abrir la base de datos: {e}");
            (None, AdblockPrefs::default())
        }
    }
}

impl App {
    fn new(gapp: &gtk::Application, flags: &Flags) -> anyhow::Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("sl-rt")
            .enable_all()
            .build()?;
        let data_dir = store_host::data_dir();
        let (store, prefs) = open_store(data_dir.as_deref());
        let blocker = adblock_host::start(rt.handle(), data_dir.clone(), &prefs);
        let widgets = store.as_ref().map(|s| {
            WidgetService::start(
                s.shared(),
                store_host::Roots::from_data_dir().widgets,
                data_dir.clone(),
                rt.handle().clone(),
                super::PickerOwner,
                Arc::new(|| schedule(STORE)),
            )
        });
        let cfg = EngineConfig {
            dev: flags.dev,
            wake: Box::new(|| {
                schedule(WAKE);
                true
            }),
            blocker: Some(blocker.clone()),
            widgets: widgets.as_ref().map(|w| w.resources.clone()),
            data_dir: data_dir.clone(),
        };
        let mut engine = GtkEngine::new(cfg)?;
        if !flags.dev && !engine.has_ui_dist() {
            tracing::warn!("no se encontró ui/dist: se usa la UI mínima integrada (npm --prefix ui run build)");
        }
        let gwin = window::create(gapp);
        gwin.set_child(Some(engine.widget()));
        engine.create_ui()?;

        // The demo must not overwrite the user's session.
        let session_enabled = store.is_some() && !flags.demo;
        if session_enabled && let Some(s) = &store {
            s.send(Job::SessionRestore);
        }
        let demo = flags.demo.then(|| Demo::start(&mut engine, flags.demo_focus));

        if let Some(secs) = flags.exit_after_secs {
            tracing::info!(secs, "STARLIGHT_EXIT_AFTER: la ventana se cerrará sola");
            let w = gwin.downgrade();
            glib::timeout_add_local_once(Duration::from_secs(secs), move || {
                if let Some(w) = w.upgrade() {
                    tracing::info!("cierre automático");
                    w.close();
                }
            });
        }
        // Debug builds only: `STARLIGHT_INSTALL_WIDGETS=<path>:<path>` installs packages at
        // start through the normal `widgets.install` path (same checks; automation/tests).
        if cfg!(debug_assertions)
            && let (Some(w), Some(list)) = (&widgets, std::env::var_os("STARLIGHT_INSTALL_WIDGETS"))
        {
            for (n, p) in std::env::split_paths(&list).enumerate() {
                let source =
                    if p.is_dir() { sl_ipc::WidgetInstallSource::Folder } else { sl_ipc::WidgetInstallSource::Slw };
                tracing::info!(path = %p.display(), "STARLIGHT_INSTALL_WIDGETS");
                let m = sl_ipc::Method::WidgetsInstall(sl_ipc::WidgetInstallParams {
                    source,
                    path: Some(p.to_string_lossy().into_owned()),
                });
                w.call(UiLayer::Base, u64::MAX - n as u64, m);
            }
        }

        gwin.connect_close_request(|_| {
            with_app(App::shutdown);
            glib::Propagation::Proceed
        });
        let mut bridge = Bridge::new(flags.demo, store);
        bridge.widgets = widgets;
        bridge.blocker = Some(blocker);
        Ok(Self {
            win: Window(gwin),
            engine,
            router: Router::default(),
            bridge,
            demo,
            started: Instant::now(),
            session_enabled,
            session_timer: false,
            adblock_timer: false,
            ticking: Rc::new(Cell::new(false)),
            rt: Some(rt),
            shut_down: false,
        })
    }

    fn pump(&mut self) {
        for launch in LAUNCHES.with(|l| std::mem::take(&mut *l.borrow_mut())) {
            tracing::info!(?launch, "arranque reenviado");
            self.bridge.broadcast(&self.engine, Event::ShellLaunch(launch.to_ipc()));
        }
        for n in self.engine.pump() {
            match n {
                HostNotice::Event(e) => {
                    if let Event::TileFocusChanged(sl_ipc::TileFocusChanged { id: Some(id) }) = &e {
                        self.router.note_focus(InputTarget::Tile(id.clone()));
                    }
                    self.bridge.on_event(&mut self.engine, e);
                }
                HostNotice::UiMessage { layer, json } => {
                    let effect = self.bridge.on_ui_message(&self.win, &mut self.engine, &mut self.router, layer, &json);
                    if let Effect::StartDrag = effect {
                        self.win.start_drag(&mut self.engine, &mut self.router);
                    }
                }
                HostNotice::CursorChanged(_) => {} // WebKit sets its own cursors
                HostNotice::Navigated { id, url, title, success } => self.bridge.on_navigated(&id, url, title, success),
                HostNotice::TileLostFocus(id) => self.router.note_lost_focus(&id),
            }
        }
        self.after_work();
    }

    fn pump_store(&mut self) {
        let done = self.bridge.store.as_ref().map(StoreService::drain).unwrap_or_default();
        for d in done {
            self.bridge.on_store_done(&self.win, &mut self.engine, d);
        }
        let done = self.bridge.widgets.as_ref().map(WidgetService::drain).unwrap_or_default();
        for d in done {
            self.bridge.on_widget_done(&mut self.engine, d);
        }
        self.after_work();
    }

    /// Flush replies, (re)arm the session save, the ad-block counter flush and ticking.
    fn after_work(&mut self) {
        self.bridge.flush_outbox(&self.engine);
        if self.engine.blocked_counts_pending() && !self.adblock_timer {
            self.adblock_timer = true;
            glib::timeout_add_local_once(sl_engine::host::BLOCKED_COUNT_INTERVAL, || {
                with_app(|app| {
                    app.adblock_timer = false;
                    for n in app.engine.flush_blocked_counts() {
                        if let HostNotice::Event(e) = n {
                            app.bridge.on_event(&mut app.engine, e);
                        }
                    }
                    app.after_work();
                });
            });
        }
        if self.bridge.take_session_dirty() && self.session_enabled && !self.session_timer {
            self.session_timer = true;
            glib::timeout_add_local_once(SESSION_SAVE, || {
                with_app(|app| {
                    app.session_timer = false;
                    app.save_session();
                });
            });
        }
        self.update_ticking();
    }

    /// Animations (focus mode, demo) run on the window's frame clock.
    fn update_ticking(&self) {
        let wanted = self.demo.is_some() || self.engine.animating();
        if !wanted || self.ticking.replace(true) {
            return;
        }
        let ticking = self.ticking.clone();
        self.engine.widget().add_tick_callback(move |_, _| {
            let more = with_app(|app| {
                app.tick();
                app.demo.is_some() || app.engine.animating()
            });
            match more {
                Some(true) => glib::ControlFlow::Continue,
                Some(false) | None if with_app(|_| ()).is_none() && more.is_none() => {
                    // Borrowed (nested loop): try again next frame.
                    glib::ControlFlow::Continue
                }
                _ => {
                    ticking.set(false);
                    glib::ControlFlow::Break
                }
            }
        });
    }

    fn tick(&mut self) {
        let client = (self.engine.widget().width().max(1) as u32, self.engine.widget().height().max(1) as u32);
        if let Some(d) = &mut self.demo {
            d.tick(&mut self.engine, client);
        }
        if let Err(e) = self.engine.tick() {
            tracing::warn!("tick: {e}");
        }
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

    /// Saves the session, finishes the store and closes every webview. Idempotent.
    pub fn shutdown(&mut self) {
        if std::mem::replace(&mut self.shut_down, true) {
            return;
        }
        tracing::info!(segundos = self.started.elapsed().as_secs(), "cerrando: guardando sesión y liberando webviews");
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
        self.engine.shutdown();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Builds the window and the app on first activation; later activations (a second
/// launch) just bring the window to the front.
fn activate(gapp: &gtk::Application, flags: &Flags) {
    let exists = APP.with(|a| a.borrow().is_some());
    if exists {
        if let Some(w) = window::main_window() {
            w.present();
        }
        return;
    }
    match App::new(gapp, flags) {
        Ok(app) => {
            let w = app.win.0.clone();
            APP.with(|a| *a.borrow_mut() = Some(app));
            w.present();
            // Anything queued while the app was being built gets processed now.
            schedule(WAKE | STORE);
        }
        Err(e) => {
            tracing::error!("no se pudo crear la ventana: {e:#}");
            START_ERROR.with(|s| *s.borrow_mut() = Some(e));
            gapp.quit();
        }
    }
}

pub fn run(flags: Flags) -> anyhow::Result<()> {
    gtk::init()?;
    let multi = std::env::var_os("STARLIGHT_MULTI_INSTANCE").is_some_and(|v| v == "1");
    let mut app_flags = gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    if multi {
        app_flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let gapp = gtk::Application::builder().application_id(APP_ID).flags(app_flags).build();
    glib::set_application_name("Starlight");
    gtk::Window::set_default_icon_name(APP_ID);

    let flags = Rc::new(flags);
    let f = flags.clone();
    gapp.connect_activate(move |gapp| activate(gapp, &f));
    // Runs in the primary instance for its own launch and for every forwarded one.
    gapp.connect_command_line(|gapp, cmdline| {
        let args: Vec<String> =
            cmdline.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        let cmds = launch::parse_args(&args);
        if !cmds.is_empty() {
            LAUNCHES.with(|l| {
                let mut l = l.borrow_mut();
                for c in cmds {
                    if l.len() < 64 {
                        l.push(c);
                    }
                }
            });
            schedule(WAKE);
        }
        if cmdline.is_remote() {
            tracing::info!("arranque reenviado desde otra instancia");
        }
        gapp.activate();
        glib::ExitCode::SUCCESS
    });

    let code = gapp.run_with_args(&std::env::args().collect::<Vec<_>>());
    // Drop the app (and its webviews) while GTK is still alive.
    let app = APP.with(|a| a.borrow_mut().take());
    drop(app);
    if let Some(e) = START_ERROR.with(|s| s.borrow_mut().take()) {
        return Err(e);
    }
    if code != glib::ExitCode::SUCCESS {
        anyhow::bail!("la aplicación terminó con código {}", code.get());
    }
    Ok(())
}
