//! Win32 application icon loader (reads embedded resource ID 1, falling back to IDI_APPLICATION).

use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, LoadIconW,
    LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
};
use windows::core::PCWSTR;

pub const APP_ICON_ID: u16 = 1;

pub struct AppIcons {
    pub big: HICON,
    pub small: HICON,
}

/// Loads the embedded Starlight application icon (both big and small sizes),
/// falling back to the default Windows application icon if missing.
pub unsafe fn load_app_icons(instance: HINSTANCE) -> AppIcons {
    let cx = unsafe { GetSystemMetrics(SM_CXICON) }.max(32);
    let cy = unsafe { GetSystemMetrics(SM_CYICON) }.max(32);
    let sm_cx = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let sm_cy = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(16);

    let res_id = PCWSTR(APP_ICON_ID as usize as *const u16);

    let big = unsafe {
        LoadImageW(Some(instance), res_id, IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR | LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default())
    };

    let small = unsafe {
        LoadImageW(Some(instance), res_id, IMAGE_ICON, sm_cx, sm_cy, LR_DEFAULTCOLOR | LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or(big)
    };

    AppIcons { big, small }
}
