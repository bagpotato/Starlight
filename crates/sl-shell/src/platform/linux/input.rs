//! Input state on Linux. GTK routes pointer and keyboard events to each webview
//! by itself (the overlay's hit regions are applied by the engine's widget tree),
//! so the router only remembers what has focus.

use sl_engine::InputTarget;
use sl_ipc::{Rect, UiLayer};

#[derive(Debug, Default)]
pub struct Router {
    focused: Option<InputTarget>,
}

impl Router {
    /// The overlay regions are applied by the engine's widget tree (`Window::set_overlay_regions`).
    pub fn set_overlay_regions(&mut self, _rects: Vec<Rect>) {}

    pub fn forget_tile(&mut self, id: &str) {
        if matches!(&self.focused, Some(InputTarget::Tile(t)) if t == id) {
            self.focused = None;
        }
    }

    #[cfg(test)]
    pub fn focused(&self) -> Option<&InputTarget> {
        self.focused.as_ref()
    }

    pub fn note_focus(&mut self, target: InputTarget) {
        self.focused = Some(target);
    }

    pub fn note_lost_focus(&mut self, id: &str) {
        if matches!(&self.focused, Some(InputTarget::Tile(t)) if t == id) {
            self.focused = Some(InputTarget::Ui(UiLayer::Base));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_bookkeeping() {
        let mut r = Router::default();
        r.note_focus(InputTarget::Tile("a".into()));
        r.note_lost_focus("b");
        assert_eq!(r.focused(), Some(&InputTarget::Tile("a".into())));
        r.note_lost_focus("a");
        assert_eq!(r.focused(), Some(&InputTarget::Ui(UiLayer::Base)));
        r.note_focus(InputTarget::Tile("a".into()));
        r.forget_tile("a");
        assert_eq!(r.focused(), None);
    }
}
