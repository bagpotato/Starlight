//! The GTK widget tree: the Linux counterpart of the DirectComposition visual tree.
//!
//! ```text
//! gtk::Overlay (root, placed in the window by the shell)
//! ├─ child      base     — UI base webview (bottom)
//! ├─ overlay[0] tiles    — `TileLayer` (a `gtk::Fixed`) with one clip box per web tile
//! └─ overlay[1] overlay  — UI overlay webview (top, transparent)
//! ```
//!
//! Input pass-through. GTK picks the topmost widget under the pointer; a widget is
//! skipped when its `contains()` says no and none of its children was picked:
//! * `TileLayer::contains` is always false, so empty space between tiles reaches
//!   the base UI.
//! * The overlay webview is an instance of a tiny `WebKitWebView` subtype whose
//!   `contains()` only accepts points inside the overlay's hit regions
//!   (`hitRegions`), so the transparent overlay never swallows clicks.

use std::cell::RefCell;
use std::sync::OnceLock;

use gtk::glib;
use gtk::glib::translate::{FromGlib, IntoGlib};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use sl_ipc::Rect;

// ------------------------------------------------------------------ tile layer

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct TileLayer;

    #[glib::object_subclass]
    impl ObjectSubclass for TileLayer {
        const NAME: &'static str = "StarlightTileLayer";
        type Type = super::TileLayer;
        type ParentType = gtk::Fixed;
    }

    impl ObjectImpl for TileLayer {}

    impl WidgetImpl for TileLayer {
        /// The layer itself is never a pick target: only its tiles are.
        fn contains(&self, _x: f64, _y: f64) -> bool {
            false
        }
    }

    impl FixedImpl for TileLayer {}
}

glib::wrapper! {
    /// `gtk::Fixed` holding the tiles; transparent to input where there is no tile.
    pub struct TileLayer(ObjectSubclass<imp::TileLayer>)
        @extends gtk::Fixed, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for TileLayer {
    fn default() -> Self {
        glib::Object::new()
    }
}

// ------------------------------------------------------------------ overlay hit regions

thread_local! {
    /// Where the overlay UI accepts input (UI CSS px).
    static OVERLAY_REGIONS: RefCell<Vec<Rect>> = const { RefCell::new(Vec::new()) };
    /// GTK logical px per UI CSS px (see [`css_scale`]).
    static CSS_SCALE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// GTK logical px per UI CSS px. WebKitGTK zooms pages by the monitor's DPI
/// (`devicePixelRatio` 1.135 on a 27" 1440p screen at GTK scale 1), so the UI's
/// CSS px are not GTK px. The UI reports its ratio (see `ui_view`).
pub fn css_scale() -> f64 {
    CSS_SCALE.with(std::cell::Cell::get)
}

/// Sets [`css_scale`]; returns whether it changed. Out-of-range values are ignored.
pub fn set_css_scale(k: f64) -> bool {
    if !(k.is_finite() && (0.25..=8.0).contains(&k)) {
        return false;
    }
    CSS_SCALE.with(|c| (c.get() - k).abs() > 1e-4 && {
        c.set(k);
        true
    })
}

/// Replaces the overlay's hit regions (already validated by the bridge).
pub fn set_overlay_regions(rects: &[Rect]) {
    OVERLAY_REGIONS.with(|r| *r.borrow_mut() = rects.to_vec());
}

/// Whether the overlay takes input at `(x, y)` (GTK px of the overlay webview).
pub fn overlay_contains(x: f64, y: f64) -> bool {
    let k = css_scale();
    OVERLAY_REGIONS.with(|r| r.borrow().iter().any(|rect| rect.contains(x / k, y / k)))
}

unsafe extern "C" fn hit_contains(_widget: *mut gtk::ffi::GtkWidget, x: f64, y: f64) -> glib::ffi::gboolean {
    overlay_contains(x, y).into_glib()
}

unsafe extern "C" fn hit_class_init(klass: glib::ffi::gpointer, _data: glib::ffi::gpointer) {
    // SAFETY: GObject calls this with the class struct of our subtype, which starts
    // with (and extends) `GtkWidgetClass`.
    unsafe {
        let widget_class = klass as *mut gtk::ffi::GtkWidgetClass;
        (*widget_class).contains = Some(hit_contains);
    }
}

/// `StarlightHitWebView`: a `WebKitWebView` subtype that only overrides
/// `GtkWidget::contains` (see the module docs). Registered once.
pub fn hit_web_view_type() -> glib::Type {
    static TYPE: OnceLock<usize> = OnceLock::new();
    let raw = *TYPE.get_or_init(|| unsafe {
        use glib::gobject_ffi;
        let parent = webkit6::ffi::webkit_web_view_get_type();
        let mut query: gobject_ffi::GTypeQuery = std::mem::zeroed();
        gobject_ffi::g_type_query(parent, &mut query);
        assert!(query.type_ != 0, "WebKitWebView no está registrado");
        gobject_ffi::g_type_register_static_simple(
            parent,
            c"StarlightHitWebView".as_ptr(),
            query.class_size,
            Some(hit_class_init),
            query.instance_size,
            None,
            0,
        )
    });
    unsafe { glib::Type::from_glib(raw) }
}

// ------------------------------------------------------------------ rounded clips

/// One display-wide stylesheet with the corner radii of every tile
/// (`.sl-tile-<n> { border-radius: rx / ry }`), rebuilt when a radius changes.
pub struct TileStyles {
    provider: gtk::CssProvider,
    radii: std::collections::BTreeMap<u64, (f64, f64)>,
}

impl Default for TileStyles {
    fn default() -> Self {
        Self::new()
    }
}

impl TileStyles {
    pub fn new() -> Self {
        let provider = gtk::CssProvider::new();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        Self { provider, radii: Default::default() }
    }

    pub fn class_of(serial: u64) -> String {
        format!("sl-tile-{serial}")
    }

    /// Sets the radii (local px) of tile `serial`; reloads the CSS only on change.
    pub fn set(&mut self, serial: u64, rx: f64, ry: f64) {
        let r = ((rx * 4.0).round() / 4.0, (ry * 4.0).round() / 4.0);
        if self.radii.get(&serial) == Some(&r) {
            return;
        }
        self.radii.insert(serial, r);
        self.reload();
    }

    pub fn remove(&mut self, serial: u64) {
        if self.radii.remove(&serial).is_some() {
            self.reload();
        }
    }

    fn reload(&self) {
        let mut css = String::from(".sl-tile { background: transparent; }\n");
        for (serial, (rx, ry)) in &self.radii {
            css.push_str(&format!(".{} {{ border-radius: {rx}px / {ry}px; }}\n", Self::class_of(*serial)));
        }
        self.provider.load_from_string(&css);
    }
}

/// Builds the root overlay and its empty tile layer.
pub fn build_root() -> (gtk::Overlay, TileLayer) {
    let root = gtk::Overlay::new();
    root.set_hexpand(true);
    root.set_vexpand(true);
    root.add_css_class("sl-root");
    let tiles = TileLayer::default();
    tiles.set_hexpand(true);
    tiles.set_vexpand(true);
    root.add_overlay(&tiles);
    // The tile layer must not make the window grow to fit off-screen tiles.
    root.set_measure_overlay(&tiles, false);
    root.set_clip_overlay(&tiles, true);
    (root, tiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_regions_are_css_px() {
        set_overlay_regions(&[Rect::new(100.0, 100.0, 50.0, 50.0)]);
        assert!(overlay_contains(120.0, 120.0));
        assert!(set_css_scale(2.0));
        assert!(!set_css_scale(2.0), "unchanged");
        assert!(!overlay_contains(120.0, 120.0));
        assert!(overlay_contains(240.0, 240.0));
        assert!(!set_css_scale(f64::NAN) && !set_css_scale(100.0));
        assert!(set_css_scale(1.0));
    }
}
