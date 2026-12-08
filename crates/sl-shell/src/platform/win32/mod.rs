//! Windows platform: Win32 window, DirectComposition + WebView2 engine, input
//! router, UI Automation, OLE drag & drop, Jump List / default-browser registration.
//!
//! Exposes the same facade as `platform::linux` (see `platform/mod.rs`).

pub mod app;
mod drop_target;
mod icon;
mod input;
mod pacing;
pub mod picker;
pub mod sysinfo;
mod system_integration;
mod uia;
mod window;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetCursorPos, GetMessageW, HTCAPTION, MB_ICONERROR, MB_OK, MSG, MessageBoxW, PostMessageW,
    SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SW_SHOW, ShowWindow, TranslateMessage, WM_CLOSE, WM_NCLBUTTONDOWN,
    WM_SYSCOMMAND,
};
use windows::core::{HSTRING, w};

pub use input::Router;

/// The web engine of this platform.
pub type Engine = sl_engine::webview2_composition::Wv2Engine;

/// Owner window of a native file picker (raw `HWND`, sendable to the picker thread).
pub type PickerOwner = isize;

/// Wakes the UI thread so queued engine / bridge work is pumped. `Send + Sync`.
#[derive(Clone, Copy, Debug)]
pub struct Waker(isize);

impl Waker {
    /// Returns whether the wake-up was posted.
    pub fn wake(&self) -> bool {
        app::wake(HWND(self.0 as *mut _))
    }
}

/// The main window, as the bridge drives it (UI thread only).
#[derive(Clone, Copy, Debug)]
pub struct Window(pub HWND);

impl Window {
    pub fn waker(&self) -> Waker {
        Waker(self.0.0 as isize)
    }

    pub fn picker_owner(&self) -> PickerOwner {
        self.0.0 as isize
    }

    fn post(&self, msg: u32, wp: usize, lp: isize) {
        unsafe {
            let _ = PostMessageW(Some(self.0), msg, WPARAM(wp), LPARAM(lp));
        }
    }

    pub fn minimize(&self) {
        self.post(WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
    }

    pub fn toggle_maximize(&self) {
        let sc = if window::is_maximized(self.0) { SC_RESTORE } else { SC_MAXIMIZE };
        self.post(WM_SYSCOMMAND, sc as usize, 0);
    }

    pub fn close(&self) {
        self.post(WM_CLOSE, 0, 0);
    }

    /// The UI's maximize button (CSS px): Snap Layouts on Windows 11.
    pub fn set_caption_buttons(&self, maximize: Option<sl_ipc::Rect>) {
        window::set_caption_buttons(maximize);
    }

    /// Where the overlay UI takes input (CSS px, validated).
    pub fn set_overlay_regions(&self, rects: &[sl_ipc::Rect]) {
        window::set_overlay_regions(rects);
    }

    /// Enters the system move loop as if the caption had been pressed.
    pub fn start_drag(&self, engine: &mut Engine, router: &mut Router) {
        router.cancel_gesture(engine);
        let mut pt = Default::default();
        unsafe {
            if GetCursorPos(&mut pt).is_err() {
                return;
            }
        }
        let lp = ((pt.y as u32 & 0xFFFF) << 16) | (pt.x as u32 & 0xFFFF);
        self.post(WM_NCLBUTTONDOWN, HTCAPTION as usize, lp as isize);
    }
}

/// Before logging: with `windows_subsystem = "windows"` there is no console; when
/// launched from a terminal, attach to it so logs are visible.
pub fn early_init() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Install flags, single instance, Jump List (may exit the process).
pub fn startup() {
    system_integration::startup();
}

/// Shows a fatal start-up error to the user.
pub fn fatal(message: &str) {
    let text = HSTRING::from(message);
    unsafe { MessageBoxW(None, &text, w!("Starlight"), MB_OK | MB_ICONERROR) };
}

/// Creates the window and runs the message loop until it closes.
pub fn run(flags: crate::Flags) -> anyhow::Result<()> {
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_err() {
            tracing::warn!("no se pudo activar DPI por monitor v2");
        }
        // OLE (STA COM + drag & drop) for RegisterDragDrop.
        OleInitialize(None)?;
    }

    window::register_class(Some(app::wndproc))?;
    let hwnd = window::create("Starlight")?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let app = app::App::new(hwnd, &flags)?;
    app::App::install(app);
    app::install_launch_handler(hwnd);
    // Anything queued while the app was being built gets processed now.
    app::wake(hwnd);

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    app::App::uninstall();
    unsafe { OleUninitialize() };
    Ok(())
}
