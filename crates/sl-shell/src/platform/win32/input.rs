//! Input routing (PLAN.md §3.1): overlay hit regions -> web tiles (rounded clip)
//! -> UI base. Mouse/pointer are forwarded in local coordinates; the target is
//! captured while a button is down so drags never change target mid-gesture.

use std::collections::HashMap;

use sl_engine::webview2_composition::{InputTarget, Wv2Engine};
use sl_engine::{InputEvent, PointerKind, Rect, TileEngine, UiLayer};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Input::Pointer::GetPointerType;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::window;

pub const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Default)]
pub struct Router {
    hover: Option<InputTarget>,
    capture: Option<InputTarget>,
    buttons_down: u32,
    tracking_leave: bool,
    focused: Option<InputTarget>,
    /// Interactive zones of the overlay, CSS px.
    overlay_regions: Vec<Rect>,
    pointer_targets: HashMap<u32, InputTarget>,
}

fn lo(v: isize) -> i32 {
    (v & 0xFFFF) as i16 as i32
}
fn hi(v: isize) -> i32 {
    ((v >> 16) & 0xFFFF) as i16 as i32
}

impl Router {
    pub fn set_overlay_regions(&mut self, rects: Vec<Rect>) {
        self.overlay_regions = rects;
    }

    pub fn hover(&self) -> Option<&InputTarget> {
        self.capture.as_ref().or(self.hover.as_ref())
    }

    /// Forget a destroyed tile.
    pub fn forget_tile(&mut self, id: &str) {
        let is = |t: &Option<InputTarget>| matches!(t, Some(InputTarget::Tile(x)) if x == id);
        if is(&self.hover) {
            self.hover = None;
        }
        if is(&self.capture) {
            self.capture = None;
            self.buttons_down = 0;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if is(&self.focused) {
            self.focused = None;
        }
        self.pointer_targets.retain(|_, t| !matches!(t, InputTarget::Tile(x) if x == id));
    }

    /// Hit test at a client point (physical px).
    pub fn target_at(&self, engine: &Wv2Engine, x: f64, y: f64) -> InputTarget {
        let dpr = engine.dpr();
        let (cx, cy) = (x / dpr, y / dpr);
        if engine.ui_is_created(UiLayer::Overlay) && self.overlay_regions.iter().any(|r| r.contains(cx, cy)) {
            return InputTarget::Ui(UiLayer::Overlay);
        }
        if let Some(id) = engine.hit_test(x, y) {
            return InputTarget::Tile(id);
        }
        InputTarget::Ui(UiLayer::Base)
    }

    fn send(engine: &mut Wv2Engine, target: &InputTarget, input: InputEvent) {
        let r = match target {
            InputTarget::Ui(l) => engine.send_ui_input(*l, input),
            InputTarget::Tile(id) => engine.send_input(id, input),
        };
        if let Err(e) = r {
            tracing::debug!(?target, "reenvío de entrada falló: {e}");
        }
    }

    fn focus(&mut self, engine: &mut Wv2Engine, target: &InputTarget) {
        if self.focused.as_ref() == Some(target) {
            return;
        }
        let r = match target {
            InputTarget::Ui(l) => engine.focus_ui(*l),
            InputTarget::Tile(id) => engine.focus(id),
        };
        if let Err(e) = r {
            tracing::debug!(?target, "MoveFocus falló: {e}");
        }
        self.focused = Some(target.clone());
    }

    pub fn focused(&self) -> Option<&InputTarget> {
        self.focused.as_ref()
    }

    /// The UI asked for focus explicitly (`shell.focusUi` / `tile.focus`).
    pub fn note_focus(&mut self, target: InputTarget) {
        self.focused = Some(target);
    }

    /// Handles WM_MOUSE* messages. Returns true when consumed.
    pub fn on_mouse(&mut self, hwnd: HWND, engine: &mut Wv2Engine, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        if msg == WM_MOUSELEAVE {
            self.tracking_leave = false;
            if self.capture.is_none()
                && let Some(old) = self.hover.take()
            {
                Self::send(engine, &old, InputEvent::Mouse { kind: WM_MOUSELEAVE, virtual_keys: 0, mouse_data: 0, x: 0.0, y: 0.0 });
            }
            return true;
        }

        let mut pt = POINT { x: lo(lp.0), y: hi(lp.0) };
        if msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL {
            // Wheel coordinates are in screen space.
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
        }
        let (x, y) = (f64::from(pt.x), f64::from(pt.y));
        // A lost WM_CAPTURECHANGED / button-up must never leave the whole window
        // stuck on one target: a move with no button down ends the gesture.
        const ANY_BUTTON: usize = 0x0001 | 0x0002 | 0x0010 | 0x0020 | 0x0040; // MK_L/R/M/X1/X2BUTTON
        if msg == WM_MOUSEMOVE && self.capture.is_some() && wp.0 & ANY_BUTTON == 0 {
            tracing::debug!("gesto sin botones pulsados: se libera la captura");
            self.capture = None;
            self.buttons_down = 0;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        let target = match &self.capture {
            Some(t) => t.clone(),
            None => self.target_at(engine, x, y),
        };

        if self.hover.as_ref() != Some(&target) && self.capture.is_none() {
            if let Some(old) = self.hover.take() {
                Self::send(engine, &old, InputEvent::Mouse { kind: WM_MOUSELEAVE, virtual_keys: 0, mouse_data: 0, x, y });
            }
            self.hover = Some(target.clone());
            apply_cursor(engine, &target);
        }
        if !self.tracking_leave {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking_leave = true;
        }

        let wp_lo = (wp.0 & 0xFFFF) as u32;
        let wp_hi = ((wp.0 >> 16) & 0xFFFF) as u32;
        let (virtual_keys, mouse_data) = match msg {
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => (wp_lo, wp_hi as u16 as i16 as i32 as u32),
            WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK => (wp_lo, wp_hi),
            _ => (wp_lo, 0),
        };

        let is_down = matches!(
            msg,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_RBUTTONDBLCLK
                | WM_MBUTTONDBLCLK
                | WM_XBUTTONDBLCLK
        );
        let is_up = matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP);
        if is_down {
            if self.buttons_down == 0 {
                self.capture = Some(target.clone());
                unsafe { SetCapture(hwnd) };
            }
            self.buttons_down += 1;
            self.focus(engine, &target);
        }

        Self::send(engine, &target, InputEvent::Mouse { kind: msg, virtual_keys, mouse_data, x, y });

        if is_up && self.buttons_down > 0 {
            self.buttons_down -= 1;
            if self.buttons_down == 0 {
                self.capture = None;
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
        }
        true
    }

    /// Capture lost (e.g. Alt+Tab or a modal move loop): end the gesture.
    pub fn on_capture_changed(&mut self) {
        self.capture = None;
        self.buttons_down = 0;
    }

    /// `WM_POINTERCAPTURECHANGED`: that touch/pen contact is over.
    pub fn on_pointer_capture_changed(&mut self, pointer_id: u32) {
        self.pointer_targets.remove(&pointer_id);
    }

    /// A tile's controller reported `LostFocus`: forget it as the focused target
    /// (otherwise `WM_SETFOCUS` / clicks would think it still has focus).
    pub fn note_lost_focus(&mut self, id: &str) {
        if matches!(&self.focused, Some(InputTarget::Tile(t)) if t == id) {
            self.focused = None;
        }
    }

    /// Current overlay hit regions (CSS px), for UI Automation hit testing.
    pub fn overlay_regions(&self) -> &[Rect] {
        &self.overlay_regions
    }

    /// Before entering the window move loop: release the gesture and tell the
    /// UI the button went up (the move loop swallows the real WM_LBUTTONUP).
    pub fn cancel_gesture(&mut self, engine: &mut Wv2Engine) {
        if let Some(t) = self.capture.take() {
            Self::send(engine, &t, InputEvent::Mouse { kind: WM_LBUTTONUP, virtual_keys: 0, mouse_data: 0, x: -1.0, y: -1.0 });
        }
        self.buttons_down = 0;
        unsafe {
            let _ = ReleaseCapture();
        }
    }

    /// Handles WM_POINTER* for touch and pen. Returns false for mouse pointers
    /// (those arrive as WM_MOUSE*).
    pub fn on_pointer(&mut self, hwnd: HWND, engine: &mut Wv2Engine, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        let pointer_id = (wp.0 & 0xFFFF) as u32;
        let mut ptype = POINTER_INPUT_TYPE::default();
        if unsafe { GetPointerType(pointer_id, &mut ptype) }.is_err() || ptype == PT_MOUSE {
            return false;
        }
        let kind = match msg {
            WM_POINTERDOWN => PointerKind::Down,
            WM_POINTERUP => PointerKind::Up,
            WM_POINTERUPDATE => PointerKind::Update,
            WM_POINTERENTER => PointerKind::Enter,
            WM_POINTERLEAVE => PointerKind::Leave,
            WM_POINTERACTIVATE => PointerKind::Activate,
            _ => return false,
        };
        let mut pt = POINT { x: lo(lp.0), y: hi(lp.0) };
        unsafe {
            let _ = ScreenToClient(hwnd, &mut pt);
        }
        let target = match self.pointer_targets.get(&pointer_id) {
            Some(t) => t.clone(),
            None => self.target_at(engine, f64::from(pt.x), f64::from(pt.y)),
        };
        if kind == PointerKind::Down {
            self.pointer_targets.insert(pointer_id, target.clone());
            self.focus(engine, &target);
        }
        let client_origin = window::client_origin(hwnd);
        Self::send(engine, &target, InputEvent::Pointer { kind, pointer_id, client_origin });
        if matches!(kind, PointerKind::Up | PointerKind::Leave) {
            self.pointer_targets.remove(&pointer_id);
        }
        true
    }

    /// WM_SETCURSOR for the client area.
    pub fn set_cursor(&self, engine: &Wv2Engine) {
        match self.hover() {
            Some(t) => apply_cursor(engine, t),
            None => unsafe {
                if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
                    SetCursor(Some(c));
                }
            },
        }
    }
}

pub fn apply_cursor(engine: &Wv2Engine, target: &InputTarget) {
    unsafe {
        match engine.cursor(target) {
            Some(c) => {
                SetCursor(Some(c));
            }
            None => {
                if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
                    SetCursor(Some(c));
                }
            }
        }
    }
}
