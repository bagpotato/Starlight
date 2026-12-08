//! OLE drag & drop into tiles (PLAN.md §3.1). In visual hosting the host owns the
//! window's `IDropTarget` and forwards each step to the webview under the cursor
//! through `ICoreWebView2CompositionController3::DragEnter/DragOver/DragLeave/Drop`
//! (routing and coordinates live in `App::drag`).

use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, RegisterDragDrop, RevokeDragDrop};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::core::{Ref, Result, implement};

use sl_engine::webview2_composition::DragOp;

#[implement(IDropTarget)]
struct DropTarget;

/// Runs one drag step against the app; `None` when the app is busy (re-entrancy).
fn step(op: DragOp, data: Option<&IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) {
    let mut e = if effect.is_null() { DROPEFFECT_NONE.0 } else { unsafe { (*effect).0 } };
    let ok = super::app::with_app(|app| app.drag(op, data, keys.0, (pt.x, pt.y), &mut e)).is_some();
    if !effect.is_null() {
        unsafe { *effect = if ok { DROPEFFECT(e) } else { DROPEFFECT_NONE } };
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        step(DragOp::Enter, data.as_ref(), keys, pt, effect);
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        step(DragOp::Over, None, keys, pt, effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        let mut e = 0;
        super::app::with_app(|app| app.drag(DragOp::Leave, None, 0, (0, 0), &mut e));
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        step(DragOp::Drop, data.as_ref(), keys, pt, effect);
        Ok(())
    }
}

/// Registers the window as a drop target (requires `OleInitialize`).
pub fn register(hwnd: HWND) {
    let target: IDropTarget = DropTarget.into();
    match unsafe { RegisterDragDrop(hwnd, &target) } {
        Ok(()) => tracing::info!("arrastrar y soltar de archivos activado"),
        Err(e) => tracing::warn!("RegisterDragDrop falló: {e}"),
    }
}

pub fn revoke(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}
