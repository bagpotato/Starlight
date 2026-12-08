//! Win32 top-level window: Mica backdrop, Windows 11 rounded corners, and a
//! custom title bar (the client area extends to the top edge; the UI draws the
//! caption and calls `window.startDrag` / `window.minimize` / ...).

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

pub const CLASS_NAME: PCWSTR = w!("StarlightWindow");

thread_local! {
    /// Maximize button of the UI's title bar, CSS px (`window.setCaptionButtons`).
    /// Kept in CSS px so a DPI change rescales it automatically.
    static MAX_BUTTON: std::cell::Cell<Option<sl_ipc::Rect>> = const { std::cell::Cell::new(None) };
    /// Mirror of the overlay's hit regions (CSS px): an overlay element drawn over
    /// the maximize button (a menu, a dialog) wins over `HTMAXBUTTON`.
    static OVERLAY_REGIONS: std::cell::RefCell<Vec<sl_ipc::Rect>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Stores the UI's maximize button rect (CSS px, already validated) so
/// `WM_NCHITTEST` reports `HTMAXBUTTON` there and Windows 11 shows Snap Layouts.
pub fn set_caption_buttons(maximize: Option<sl_ipc::Rect>) {
    MAX_BUTTON.with(|m| m.set(maximize.filter(|r| r.w > 0.0 && r.h > 0.0)));
}

pub fn set_overlay_regions(rects: &[sl_ipc::Rect]) {
    OVERLAY_REGIONS.with(|r| *r.borrow_mut() = rects.to_vec());
}

/// Whether a client point (physical px) is on the UI's maximize button at `dpr`
/// and not covered by an overlay region.
pub fn on_max_button(x: i32, y: i32, dpr: f64) -> bool {
    let Some(r) = MAX_BUTTON.with(|m| m.get()) else { return false };
    let (cx, cy) = (f64::from(x) / dpr, f64::from(y) / dpr);
    if OVERLAY_REGIONS.with(|o| o.borrow().iter().any(|o| o.contains(cx, cy))) {
        return false;
    }
    let p = r.scaled(dpr);
    let (fx, fy) = (f64::from(x), f64::from(y));
    fx >= p.x.floor() && fx < (p.x + p.w).ceil() && fy >= p.y.floor() && fy < (p.y + p.h).ceil()
}

pub fn register_class(wndproc: WNDPROC) -> windows::core::Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let icons = super::icon::load_app_icons(instance.into());
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: wndproc,
            hInstance: instance.into(),
            hIcon: icons.big,
            hIconSm: icons.small,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

pub fn create(title: &str) -> windows::core::Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let title = windows::core::HSTRING::from(title);
        // NOREDIRECTIONBITMAP: no GDI surface; DirectComposition content blends
        // directly with the Mica backdrop.
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            CLASS_NAME,
            &title,
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1440,
            900,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // Size the window for its monitor's DPI (created at 96-dpi logical size).
        let dpi = GetDpiForWindow(hwnd).max(96);
        let (w, h) = (1440 * dpi as i32 / 96, 900 * dpi as i32 / 96);
        SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED)?;
        Ok(hwnd)
    }
}

/// Mica + rounded corners + dark title-frame following the system theme.
pub fn apply_backdrop(hwnd: HWND) {
    unsafe {
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        if let Err(e) = DwmExtendFrameIntoClientArea(hwnd, &margins) {
            tracing::warn!("DwmExtendFrameIntoClientArea: {e}");
        }
        let dark = BOOL::from(system_prefers_dark());
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as _,
            std::mem::size_of::<BOOL>() as u32,
        );
        let corners = DWMWCP_ROUND;
        if let Err(e) = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corners as *const _ as _,
            std::mem::size_of_val(&corners) as u32,
        ) {
            tracing::warn!("esquinas redondeadas no disponibles (¿Windows 10?): {e}");
        }
        let backdrop = DWMSBT_MAINWINDOW;
        match DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as _,
            std::mem::size_of_val(&backdrop) as u32,
        ) {
            Ok(()) => tracing::info!("fondo Mica activado"),
            Err(e) => tracing::warn!("Mica no disponible (requiere Windows 11 22H2+): {e}"),
        }
    }
}

fn system_prefers_dark() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let mut value: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as _),
            Some(&mut size),
        )
    };
    r.is_ok() && value == 0
}

fn frame_thickness(hwnd: HWND) -> (i32, i32) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let pad = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        (GetSystemMetricsForDpi(SM_CXFRAME, dpi) + pad, GetSystemMetricsForDpi(SM_CYFRAME, dpi) + pad)
    }
}

pub fn is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd).as_bool() }
}

/// `WM_NCCALCSIZE` with `wParam = TRUE`: keep the standard (invisible on Win11)
/// left/right/bottom resize borders, remove the caption so the client reaches
/// the top edge. When maximized, keep the top inside the monitor.
pub fn nc_calc_size(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = lparam.0 as *mut NCCALCSIZE_PARAMS;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, WM_NCCALCSIZE, wparam, lparam) };
    }
    unsafe {
        let params = &mut *ptr;
        let original_top = params.rgrc[0].top;
        let r = DefWindowProcW(hwnd, WM_NCCALCSIZE, wparam, lparam);
        if r.0 != 0 {
            return r;
        }
        params.rgrc[0].top = original_top;
        if is_maximized(hwnd) {
            params.rgrc[0].top += frame_thickness(hwnd).1;
        }
        LRESULT(0)
    }
}

/// `WM_NCHITTEST`: DefWindowProc handles the side/bottom borders; the top resize
/// strip lives inside our client area, everything else is client (the UI
/// decides what is a caption via `window.startDrag`).
pub fn nc_hit_test(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let r = DefWindowProcW(hwnd, WM_NCHITTEST, wparam, lparam);
        if r.0 as u32 != HTCLIENT {
            return r;
        }
        let mut pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
        if !is_maximized(hwnd) && pt.y < frame_thickness(hwnd).1 {
            return LRESULT(HTTOP as isize);
        }
        if on_max_button(pt.x, pt.y, dpr(hwnd)) {
            return LRESULT(HTMAXBUTTON as isize);
        }
        LRESULT(HTCLIENT as isize)
    }
}

pub fn client_size(hwnd: HWND) -> (u32, u32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32)
}

pub fn dpr(hwnd: HWND) -> f64 {
    f64::from(unsafe { GetDpiForWindow(hwnd) }.max(96)) / 96.0
}

/// Screen position of the client area's (0,0).
pub fn client_origin(hwnd: HWND) -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
    }
    (pt.x, pt.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_button_rect_is_scaled_and_clearable() {
        set_caption_buttons(Some(sl_ipc::Rect::new(100.0, 0.0, 46.0, 32.0)));
        assert!(on_max_button(150, 0, 1.5));
        assert!(on_max_button(218, 47, 1.5));
        assert!(!on_max_button(149, 10, 1.5));
        assert!(!on_max_button(219, 10, 1.5));
        assert!(!on_max_button(160, 48, 1.5));
        // DPI change: the same CSS rect follows the new ratio.
        assert!(on_max_button(290, 60, 2.0));
        assert!(!on_max_button(290, 60, 1.0));
        // An overlay region over the button wins.
        set_overlay_regions(&[sl_ipc::Rect::new(90.0, 0.0, 200.0, 100.0)]);
        assert!(!on_max_button(150, 10, 1.5));
        set_overlay_regions(&[]);
        assert!(on_max_button(150, 10, 1.5));
        set_caption_buttons(None);
        assert!(!on_max_button(160, 10, 1.5));
    }
}
