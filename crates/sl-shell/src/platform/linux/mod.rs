//! Linux platform: GTK 4 window + WebKitGTK 6 engine.
//!
//! | Module    | Role                                                              |
//! |-----------|-------------------------------------------------------------------|
//! | `app`     | `gtk::Application` (single instance, URL forwarding), app state, pump |
//! | `window`  | main window (CSD without header bar), title-bar drag               |
//! | `input`   | focus bookkeeping (GTK routes input itself)                         |
//! | `picker`  | GTK file / folder dialogs for worker threads                        |
//! | `sysinfo` | `/proc` CPU and memory for the system monitor widget                |
//!
//! Exposes the same facade as `platform::win32` (see `platform/mod.rs`).

pub mod app;
mod input;
pub mod picker;
pub mod sysinfo;
mod window;

pub use input::Router;

/// The web engine of this platform.
pub type Engine = sl_engine::webkitgtk::GtkEngine;

/// GTK dialogs find the main window themselves; nothing to carry across threads.
#[derive(Clone, Copy, Debug, Default)]
pub struct PickerOwner;

/// Wakes the UI thread so queued engine / bridge work is pumped. `Send + Sync`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Waker;

impl Waker {
    /// Always schedules (the main loop accepts sources from any thread).
    pub fn wake(&self) -> bool {
        app::schedule(app::WAKE);
        true
    }
}

/// The main window, as the bridge drives it (UI thread only).
#[derive(Clone, Debug)]
pub struct Window(pub gtk::ApplicationWindow);

impl Window {
    pub fn waker(&self) -> Waker {
        Waker
    }

    pub fn picker_owner(&self) -> PickerOwner {
        PickerOwner
    }

    pub fn minimize(&self) {
        use gtk::prelude::*;
        self.0.minimize();
    }

    pub fn toggle_maximize(&self) {
        window::toggle_maximize(&self.0);
    }

    pub fn close(&self) {
        use gtk::prelude::*;
        // Outside the current borrow: `close` runs `close-request` synchronously.
        let w = self.0.clone();
        gtk::glib::idle_add_local_once(move || w.close());
    }

    /// Snap Layouts are Windows-only; GTK handles maximize itself.
    pub fn set_caption_buttons(&self, _maximize: Option<sl_ipc::Rect>) {}

    /// Where the overlay UI takes input (CSS px, validated).
    pub fn set_overlay_regions(&self, rects: &[sl_ipc::Rect]) {
        sl_engine::webkitgtk::set_overlay_regions(rects);
    }

    /// Interactive move from the press that started the UI's drag.
    pub fn start_drag(&self, _engine: &mut Engine, _router: &mut Router) {
        window::start_drag(&self.0);
    }
}

/// Environment fixes that WebKit's child processes inherit.
///
/// With NVIDIA's driver, GStreamer's OpenGL video sink can kill the web process
/// with `SIGFPE` inside `libnvidia-eglcore` (seen on YouTube), so it is turned off.
/// Setting `WEBKIT_GST_DISABLE_GL_SINK=0` turns it back on.
pub fn early_init() {
    const GL_SINK: &str = "WEBKIT_GST_DISABLE_GL_SINK";
    if std::path::Path::new("/proc/driver/nvidia/version").exists()
        && std::env::var_os(GL_SINK).is_none()
    {
        // SAFETY: first call in `main`, before any other thread exists.
        unsafe { std::env::set_var(GL_SINK, "1") };
    }
}

/// Single instance and command-line forwarding are handled by `gtk::Application`
/// inside [`run`].
pub fn startup() {}

/// Reports a fatal start-up error (the window may not exist).
pub fn fatal(message: &str) {
    eprintln!("{message}");
}

/// Runs the GTK application until its window closes.
pub fn run(flags: crate::Flags) -> anyhow::Result<()> {
    app::run(flags)
}
