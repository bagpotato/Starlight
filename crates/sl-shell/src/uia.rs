//! UI Automation for a visual-hosting window (PLAN.md §3.1): WebView2 in
//! composition mode has no HWND per page, so the window answers `WM_GETOBJECT`
//! with its own fragment root whose children are, in reading order, the UI base,
//! every visible tile and the overlay. Each child is a small `Pane` fragment
//! ("Tarjeta: <title>") whose only child is the webview's `AutomationProvider`,
//! so Narrator / NVDA reach the page content.
//!
//! Providers run on the UI thread (`ProviderOptions_UseComThreading`, STA) and read
//! a thread-local model the app refreshes on `WM_GETOBJECT` and after each pump.

#![allow(non_upper_case_globals)] // UIA constants are matched by their SDK names.

use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};
use std::mem::ManuallyDrop;

use sl_engine::webview2_composition::{AutomationChild, InputTarget};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_BSTR, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Error, IUnknown, Interface, Result, implement};

/// One child of the root, with its rect already in screen px.
struct Entry {
    key: String,
    name: String,
    rect: UiaRect,
    scale: (f64, f64),
    provider: Option<IUnknown>,
    z: usize,
}

#[derive(Default)]
struct Model {
    /// Screen position of the client area (where every webview believes it is).
    origin: (f64, f64),
    entries: Vec<Entry>,
    /// Overlay hit regions in client px (only those parts of the overlay are on top).
    overlay: Vec<sl_ipc::Rect>,
    focused: Option<String>,
}

thread_local! {
    static MODEL: RefCell<Model> = RefCell::default();
    static ROOT: RefCell<Option<IRawElementProviderSimple>> = const { RefCell::new(None) };
    /// Set once a client asked for the tree (no work before that).
    static IN_USE: Cell<bool> = const { Cell::new(false) };
}

fn key_of(t: &InputTarget) -> String {
    match t {
        InputTarget::Ui(sl_ipc::UiLayer::Base) => "ui:base".into(),
        InputTarget::Ui(sl_ipc::UiLayer::Overlay) => "ui:overlay".into(),
        InputTarget::Tile(id) => format!("tile:{id}"),
    }
}

pub fn in_use() -> bool {
    IN_USE.with(Cell::get)
}

/// Rebuilds the model from the engine (children + focus).
pub fn refresh(hwnd: HWND, children: Vec<AutomationChild>, focused: Option<&InputTarget>, overlay: Vec<sl_ipc::Rect>) {
    let mut origin = POINT::default();
    unsafe {
        let _ = ClientToScreen(hwnd, &mut origin);
    }
    let (ox, oy) = (f64::from(origin.x), f64::from(origin.y));
    let entries = children
        .into_iter()
        .map(|c| Entry {
            key: key_of(&c.target),
            name: c.name,
            rect: UiaRect {
                left: ox + c.rect.0,
                top: oy + c.rect.1,
                width: (c.rect.2 - c.rect.0).max(0.0),
                height: (c.rect.3 - c.rect.1).max(0.0),
            },
            scale: c.scale,
            z: c.z,
            provider: c.provider,
        })
        .collect();
    MODEL.with(|m| {
        let mut m = m.borrow_mut();
        m.origin = (ox, oy);
        m.entries = entries;
        m.overlay = overlay;
        m.focused = focused.map(key_of);
    });
}

/// Answers `WM_GETOBJECT` for `UiaRootObjectId`.
pub fn answer(hwnd: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
    IN_USE.with(|u| u.set(true));
    let root = ROOT.with(|r| r.borrow_mut().get_or_insert_with(|| Root { hwnd }.into()).clone());
    unsafe { UiaReturnRawElementProvider(hwnd, wp, lp, &root) }
}

/// Releases the providers handed to UIA (call on `WM_DESTROY`).
pub fn shutdown(hwnd: HWND) {
    unsafe {
        let _ = UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None::<&IRawElementProviderSimple>);
    }
    if let Some(root) = ROOT.with(|r| r.borrow_mut().take()) {
        unsafe {
            let _ = UiaDisconnectProvider(&root);
        }
    }
    MODEL.with(|m| *m.borrow_mut() = Model::default());
}

fn root_fragment() -> Option<IRawElementProviderFragment> {
    ROOT.with(|r| r.borrow().as_ref().and_then(|p| p.cast().ok()))
}

fn child_fragment(index: usize) -> Option<IRawElementProviderFragment> {
    let key = MODEL.with(|m| m.borrow().entries.get(index).map(|e| e.key.clone()))?;
    let c: IRawElementProviderSimple = Child { key }.into();
    c.cast().ok()
}

fn index_of(key: &str) -> Option<usize> {
    MODEL.with(|m| m.borrow().entries.iter().position(|e| e.key == key))
}

/// `S_OK` with a null out-pointer.
fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn var_i4(v: i32) -> VARIANT {
    let mut var = VARIANT::default();
    unsafe {
        let inner = &mut *var.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = v;
    }
    var
}

fn var_bool(v: bool) -> VARIANT {
    let mut var = VARIANT::default();
    unsafe {
        let inner = &mut *var.Anonymous.Anonymous;
        inner.vt = VT_BOOL;
        inner.Anonymous.boolVal = windows::Win32::Foundation::VARIANT_BOOL(if v { -1 } else { 0 });
    }
    var
}

fn var_str(s: &str) -> VARIANT {
    let mut var = VARIANT::default();
    unsafe {
        let inner = &mut *var.Anonymous.Anonymous;
        inner.vt = VT_BSTR;
        inner.Anonymous.bstrVal = ManuallyDrop::new(BSTR::from(s));
    }
    var
}

fn runtime_id(key: &str) -> Result<*mut SAFEARRAY> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    let ids = [UiaAppendRuntimeId as i32, (h.finish() & 0x7FFF_FFFF) as i32];
    unsafe {
        let sa = SafeArrayCreateVector(VT_I4, 0, ids.len() as u32);
        if sa.is_null() {
            return Err(Error::from_thread());
        }
        for (i, v) in ids.iter().enumerate() {
            let idx = i as i32;
            if let Err(e) = SafeArrayPutElement(sa, &idx, (v as *const i32).cast()) {
                let _ = SafeArrayDestroy(sa); // never leak the array on failure
                return Err(e);
            }
        }
        Ok(sa)
    }
}

// ------------------------------------------------------------------ root

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IRawElementProviderHwndOverride
)]
struct Root {
    hwnd: HWND,
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _id: UIA_PATTERN_ID) -> Result<IUnknown> {
        none()
    }
    fn GetPropertyValue(&self, _id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        // Name, control type, etc. come from the HWND host provider.
        Ok(VARIANT::default())
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.hwnd) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let n = MODEL.with(|m| m.borrow().entries.len());
        let r = match direction {
            NavigateDirection_FirstChild if n > 0 => child_fragment(0),
            NavigateDirection_LastChild if n > 0 => child_fragment(n - 1),
            _ => None,
        };
        r.map_or_else(none, Ok)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut()) // the host HWND provides it
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default()) // the host HWND provides it
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        ROOT.with(|r| r.borrow().as_ref().map(|p| p.cast())).unwrap_or_else(none)
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        // Paint order, topmost first: the overlay only where it has hit regions,
        // then tiles by their DirectComposition z (not reading order), then the base.
        let hit = MODEL.with(|m| {
            let m = m.borrow();
            let inside = |e: &Entry| x >= e.rect.left && y >= e.rect.top && x < e.rect.left + e.rect.width && y < e.rect.top + e.rect.height;
            let (cx, cy) = (x - m.origin.0, y - m.origin.1);
            if m.overlay.iter().any(|r| r.contains(cx, cy))
                && let Some(i) = m.entries.iter().position(|e| e.key == "ui:overlay")
            {
                return Some(i);
            }
            m.entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.key.starts_with("tile:") && inside(e))
                .max_by_key(|(_, e)| e.z)
                .map(|(i, _)| i)
                .or_else(|| m.entries.iter().position(|e| e.key == "ui:base" && inside(e)))
        });
        // Drill into the page: the webview thinks it sits at the client origin,
        // unscaled, so map the point into that space.
        let drill = hit.and_then(|i| {
            MODEL.with(|m| {
                let m = m.borrow();
                let e = &m.entries[i];
                let root = e.provider.as_ref()?.cast::<IRawElementProviderFragmentRoot>().ok()?;
                let lx = m.origin.0 + (x - e.rect.left) / e.scale.0.max(1e-6);
                let ly = m.origin.1 + (y - e.rect.top) / e.scale.1.max(1e-6);
                Some((root, lx, ly))
            })
        });
        if let Some((root, lx, ly)) = drill {
            match unsafe { root.ElementProviderFromPoint(lx, ly) } {
                Ok(f) => {
                    tracing::trace!(x, y, lx, ly, "uia: punto dentro de la página");
                    return Ok(f);
                }
                Err(_) => tracing::trace!(x, y, lx, ly, "uia: la página no devolvió elemento"),
            }
        }
        hit.and_then(child_fragment).map_or_else(none, Ok)
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let (idx, provider) = MODEL.with(|m| {
            let m = m.borrow();
            let i = m.focused.as_ref().and_then(|k| m.entries.iter().position(|e| &e.key == k));
            (i, i.and_then(|i| m.entries[i].provider.clone()))
        });
        // Inside the page: let the webview report its focused element.
        if let Some(root) = provider.and_then(|p| p.cast::<IRawElementProviderFragmentRoot>().ok())
            && let Ok(f) = unsafe { root.GetFocus() }
        {
            return Ok(f);
        }
        idx.and_then(child_fragment).map_or_else(none, Ok)
    }
}

/// WebView2 hosts each webview's accessibility on an internal `Chrome_WidgetWin_0`
/// child HWND; UIA asks the parent for an override provider for those windows and
/// WebView2 hands back the page's tree (`GetAutomationProviderForWindow`).
impl IRawElementProviderHwndOverride_Impl for Root_Impl {
    fn GetOverrideProviderForHwnd(&self, hwnd: HWND) -> Result<IRawElementProviderSimple> {
        let p = crate::app::with_app(|app| app.automation_provider_for_window(hwnd)).flatten();
        tracing::trace!(hwnd = hwnd.0 as isize, found = p.is_some(), "uia: GetOverrideProviderForHwnd");
        p.and_then(|p| p.cast::<IRawElementProviderSimple>().ok()).map_or_else(none, Ok)
    }
}

// ------------------------------------------------------------------ children

#[implement(IRawElementProviderSimple, IRawElementProviderFragment)]
struct Child {
    key: String,
}

impl Child_Impl {
    fn with_entry<R>(&self, f: impl FnOnce(&Entry) -> R) -> Option<R> {
        MODEL.with(|m| m.borrow().entries.iter().find(|e| e.key == self.key).map(f))
    }
}

impl IRawElementProviderSimple_Impl for Child_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _id: UIA_PATTERN_ID) -> Result<IUnknown> {
        none()
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match id {
            UIA_NamePropertyId => var_str(&self.with_entry(|e| e.name.clone()).unwrap_or_default()),
            UIA_ControlTypePropertyId => var_i4(UIA_PaneControlTypeId.0),
            UIA_AutomationIdPropertyId => var_str(&self.key),
            UIA_IsKeyboardFocusablePropertyId => var_bool(false),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => var_bool(true),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        none()
    }
}

impl IRawElementProviderFragment_Impl for Child_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let r = match direction {
            NavigateDirection_Parent => root_fragment(),
            NavigateDirection_NextSibling => index_of(&self.key).and_then(|i| child_fragment(i + 1)),
            NavigateDirection_PreviousSibling => {
                index_of(&self.key).and_then(|i| i.checked_sub(1)).and_then(child_fragment)
            }
            // The webview's own root reports our HWND as its host, so UIA would merge
            // it with the window element (a cycle back to this root). Expose its
            // children (the page's document) directly instead.
            // WebView2's provider is an override provider hosted on its own
            // `Chrome_WidgetWin_0` HWND: UIA merges them and the page's tree comes
            // from that HWND, so the webview element is this pane's only child.
            // The webview's root reports its `Chrome_WidgetWin_0` HWND as host, so
            // UIA merges it with that window (whose parent is ours) and walking it
            // loops back to this root. Expose the page's own top-level fragments
            // (the document) directly instead. If it exposes none (observed with
            // the WebView2 runtime here, even with --force-renderer-accessibility),
            // the pane is a leaf: returning the root itself made UIA walk in a loop.
            NavigateDirection_FirstChild | NavigateDirection_LastChild => {
                self.with_entry(|e| e.provider.clone()).flatten().and_then(|p| {
                    let root = p.cast::<IRawElementProviderFragment>().ok()?;
                    unsafe { root.Navigate(direction) }.ok()
                })
            }
            _ => None,
        };
        r.map_or_else(none, Ok)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        runtime_id(&self.key)
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(self.with_entry(|e| e.rect).unwrap_or_default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        ROOT.with(|r| r.borrow().as_ref().map(|p| p.cast())).unwrap_or_else(none)
    }
}
