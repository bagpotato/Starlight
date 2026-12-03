//! Forwarding of mouse and pointer (touch/pen) input to a composition controller
//! (`SendMouseInput` / `SendPointerInput`) in the page's local coordinates.

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOUSE_EVENT_KIND, COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS,
    COREWEBVIEW2_POINTER_EVENT_KIND, COREWEBVIEW2_POINTER_EVENT_KIND_ACTIVATE, COREWEBVIEW2_POINTER_EVENT_KIND_DOWN,
    COREWEBVIEW2_POINTER_EVENT_KIND_ENTER, COREWEBVIEW2_POINTER_EVENT_KIND_LEAVE, COREWEBVIEW2_POINTER_EVENT_KIND_UP,
    COREWEBVIEW2_POINTER_EVENT_KIND_UPDATE, ICoreWebView2CompositionController, ICoreWebView2Environment3,
};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::UI::Input::Pointer::{
    GetPointerDeviceRects, GetPointerInfo, GetPointerPenInfo, GetPointerTouchInfo, GetPointerType, POINTER_INFO,
    POINTER_PEN_INFO, POINTER_TOUCH_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{POINTER_INPUT_TYPE, PT_PEN, PT_TOUCH};

use crate::geometry::Placement;
use crate::{InputEvent, PointerKind, Result};

const WM_MOUSELEAVE: u32 = 0x02A3;

pub fn forward(
    env: &ICoreWebView2Environment3,
    cc: &ICoreWebView2CompositionController,
    place: &Placement,
    input: InputEvent,
) -> Result<()> {
    match input {
        InputEvent::Mouse { kind, virtual_keys, mouse_data, x, y } => {
            let pt = if kind == WM_MOUSELEAVE {
                POINT::default()
            } else {
                let (lx, ly) = place.to_local(x, y);
                POINT { x: lx.round() as i32, y: ly.round() as i32 }
            };
            let kind = if kind == WM_MOUSELEAVE {
                COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE
            } else {
                COREWEBVIEW2_MOUSE_EVENT_KIND(kind as i32)
            };
            unsafe {
                cc.SendMouseInput(kind, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(virtual_keys as i32), mouse_data, pt)?;
            }
            Ok(())
        }
        InputEvent::Pointer { kind, pointer_id, client_origin } => {
            forward_pointer(env, cc, place, kind, pointer_id, client_origin)
        }
    }
}

fn pointer_kind(k: PointerKind) -> COREWEBVIEW2_POINTER_EVENT_KIND {
    match k {
        PointerKind::Activate => COREWEBVIEW2_POINTER_EVENT_KIND_ACTIVATE,
        PointerKind::Down => COREWEBVIEW2_POINTER_EVENT_KIND_DOWN,
        PointerKind::Enter => COREWEBVIEW2_POINTER_EVENT_KIND_ENTER,
        PointerKind::Leave => COREWEBVIEW2_POINTER_EVENT_KIND_LEAVE,
        PointerKind::Up => COREWEBVIEW2_POINTER_EVENT_KIND_UP,
        PointerKind::Update => COREWEBVIEW2_POINTER_EVENT_KIND_UPDATE,
    }
}

/// Builds an `ICoreWebView2PointerInfo` from `GetPointerInfo` and maps every
/// location from screen px to the page's local px (and himetric accordingly).
fn forward_pointer(
    env: &ICoreWebView2Environment3,
    cc: &ICoreWebView2CompositionController,
    place: &Placement,
    kind: PointerKind,
    pointer_id: u32,
    origin: (i32, i32),
) -> Result<()> {
    unsafe {
        let mut ptype = POINTER_INPUT_TYPE::default();
        GetPointerType(pointer_id, &mut ptype)?;
        let mut touch = POINTER_TOUCH_INFO::default();
        let mut pen = POINTER_PEN_INFO::default();
        let info: POINTER_INFO = if ptype == PT_TOUCH {
            GetPointerTouchInfo(pointer_id, &mut touch)?;
            touch.pointerInfo
        } else if ptype == PT_PEN {
            GetPointerPenInfo(pointer_id, &mut pen)?;
            pen.pointerInfo
        } else {
            let mut i = POINTER_INFO::default();
            GetPointerInfo(pointer_id, &mut i)?;
            i
        };

        let mut device_rect = RECT::default();
        let mut display_rect = RECT::default();
        let _ = GetPointerDeviceRects(info.sourceDevice, &mut device_rect, &mut display_rect);
        // himetric units per screen pixel (falls back to the nominal 2540/96).
        let hx = ratio(device_rect.right - device_rect.left, display_rect.right - display_rect.left);
        let hy = ratio(device_rect.bottom - device_rect.top, display_rect.bottom - display_rect.top);

        let to_local = |p: POINT| -> POINT {
            let (lx, ly) = place.to_local(f64::from(p.x - origin.0), f64::from(p.y - origin.1));
            POINT { x: lx.round() as i32, y: ly.round() as i32 }
        };
        let to_himetric = |p: POINT| POINT { x: (f64::from(p.x) * hx) as i32, y: (f64::from(p.y) * hy) as i32 };
        let map_rect = |r: RECT| -> RECT {
            let a = to_local(POINT { x: r.left, y: r.top });
            let b = to_local(POINT { x: r.right, y: r.bottom });
            RECT { left: a.x, top: a.y, right: b.x, bottom: b.y }
        };

        let pi = env.CreateCoreWebView2PointerInfo()?;
        pi.SetPointerKind(ptype.0 as u32)?;
        pi.SetPointerId(info.pointerId)?;
        pi.SetFrameId(info.frameId)?;
        pi.SetPointerFlags(info.pointerFlags.0)?;
        pi.SetPointerDeviceRect(device_rect)?;
        pi.SetDisplayRect(display_rect)?;
        let px = to_local(info.ptPixelLocation);
        let px_raw = to_local(info.ptPixelLocationRaw);
        pi.SetPixelLocation(px)?;
        pi.SetPixelLocationRaw(px_raw)?;
        pi.SetHimetricLocation(to_himetric(px))?;
        pi.SetHimetricLocationRaw(to_himetric(px_raw))?;
        pi.SetTime(info.dwTime)?;
        pi.SetHistoryCount(info.historyCount)?;
        pi.SetInputData(info.InputData)?;
        pi.SetKeyStates(info.dwKeyStates)?;
        pi.SetPerformanceCount(info.PerformanceCount)?;
        pi.SetButtonChangeKind(info.ButtonChangeType.0)?;
        if ptype == PT_TOUCH {
            pi.SetTouchFlags(touch.touchFlags)?;
            pi.SetTouchMask(touch.touchMask)?;
            pi.SetTouchContact(map_rect(touch.rcContact))?;
            pi.SetTouchContactRaw(map_rect(touch.rcContactRaw))?;
            pi.SetTouchOrientation(touch.orientation)?;
            pi.SetTouchPressure(touch.pressure)?;
        } else if ptype == PT_PEN {
            pi.SetPenFlags(pen.penFlags)?;
            pi.SetPenMask(pen.penMask)?;
            pi.SetPenPressure(pen.pressure)?;
            pi.SetPenRotation(pen.rotation)?;
            pi.SetPenTiltX(pen.tiltX)?;
            pi.SetPenTiltY(pen.tiltY)?;
        }
        cc.SendPointerInput(pointer_kind(kind), &pi)?;
    }
    Ok(())
}

fn ratio(himetric: i32, px: i32) -> f64 {
    if himetric > 0 && px > 0 { f64::from(himetric) / f64::from(px) } else { 2540.0 / 96.0 }
}
