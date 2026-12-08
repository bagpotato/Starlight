//! The main window: client-side decorations without a visible header bar (the UI
//! draws its own title bar and calls `window.startDrag` / `window.minimize` / ...),
//! GTK still provides the shadow and the resize edges.

use std::cell::RefCell;

use gtk::prelude::*;
use gtk::{gdk, glib};

/// Background behind the (transparent) UI, until the UI paints its wallpaper.
const WINDOW_CSS: &str = "window.starlight { background-color: #0b0d14; }";

/// A button press: device, button, x, y, event time.
type Press = (gdk::Device, u32, f64, f64, u32);

thread_local! {
    static MAIN: RefCell<Option<glib::WeakRef<gtk::ApplicationWindow>>> = const { RefCell::new(None) };
    /// The last button press inside the window: `window.startDrag` arrives over IPC a
    /// few ms after it and needs its device, button, position and time.
    static LAST_PRESS: RefCell<Option<Press>> = const { RefCell::new(None) };
}

pub fn main_window() -> Option<gtk::ApplicationWindow> {
    MAIN.with(|m| m.borrow().as_ref().and_then(|w| w.upgrade()))
}

pub fn create(app: &gtk::Application) -> gtk::ApplicationWindow {
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Starlight")
        .default_width(1360)
        .default_height(860)
        .icon_name("io.github.bagpotato.Starlight")
        .build();
    win.add_css_class("starlight");
    // An empty title bar widget keeps client-side decorations (shadow, resize
    // edges, rounded corners) without GTK's header bar.
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.set_visible(false);
    win.set_titlebar(Some(&bar));

    let provider = gtk::CssProvider::new();
    provider.load_from_string(WINDOW_CSS);
    gtk::style_context_add_provider_for_display(&WidgetExt::display(&win), &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let press = gtk::GestureClick::new();
    press.set_button(0);
    press.set_propagation_phase(gtk::PropagationPhase::Capture);
    press.connect_pressed(|g, _, x, y| {
        if let Some(dev) = g.current_event_device() {
            LAST_PRESS.with(|p| *p.borrow_mut() = Some((dev, g.current_button(), x, y, g.current_event_time())));
        }
    });
    win.add_controller(press);
    MAIN.with(|m| *m.borrow_mut() = Some(win.downgrade()));
    win
}

/// Starts an interactive move from the last press (the UI's title bar).
pub fn start_drag(win: &gtk::ApplicationWindow) {
    let Some((device, button, x, y, time)) = LAST_PRESS.with(|p| p.borrow_mut().take()) else { return };
    let Some(toplevel) = win.surface().and_then(|s| s.downcast::<gdk::Toplevel>().ok()) else { return };
    // Widget coordinates -> surface coordinates (the CSD shadow is outside the widget).
    let (ox, oy) = win.surface_transform();
    toplevel.begin_move(&device, button as i32, x + ox, y + oy, time);
}

pub fn toggle_maximize(win: &gtk::ApplicationWindow) {
    if win.is_maximized() {
        win.unmaximize();
    } else {
        win.maximize();
    }
}
