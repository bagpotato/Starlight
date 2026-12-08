//! Vsync-aligned frame pacing (replaces the old 10 ms `WM_TIMER`).
//!
//! A pacing thread blocks on the compositor clock (`DCompositionWaitForCompositorClock`,
//! Windows 11; loaded dynamically so Windows 10 still starts) or, as a fallback, on
//! `DwmFlush` (returns after each DWM composition pass). After every vblank it posts
//! one `WM_APP_TICK` to the window, never more than one in flight, and only while
//! someone needs ticks (the demo, a focus animation). Idle, it parks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{s, w};

#[derive(Default)]
struct Flags {
    active: AtomicBool,
    /// A tick was posted and not yet handled by the UI thread.
    pending: AtomicBool,
    stop: AtomicBool,
    /// When the in-flight tick was posted (ms since the pacer started).
    posted_at: AtomicU64,
}

/// An unacknowledged tick older than this is considered lost.
const STALL_MS: u64 = 250;

pub struct Pacer {
    flags: Arc<Flags>,
    thread: Option<JoinHandle<()>>,
}

type WaitForCompositorClock = unsafe extern "system" fn(count: u32, handles: *const isize, timeout_ms: u32) -> u32;

/// How the pacing thread waits for the next frame.
#[derive(Clone, Copy)]
enum Clock {
    Compositor(WaitForCompositorClock),
    DwmFlush,
}

impl Clock {
    fn detect() -> Self {
        unsafe {
            // dcomp.dll is already loaded (imported by the compositor); otherwise
            // load it only from System32, never from the search path.
            let module = GetModuleHandleW(w!("dcomp.dll"))
                .or_else(|_| LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32));
            if let Ok(dcomp) = module
                && let Some(f) = GetProcAddress(dcomp, s!("DCompositionWaitForCompositorClock"))
            {
                return Clock::Compositor(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    WaitForCompositorClock,
                >(f));
            }
        }
        Clock::DwmFlush
    }

    fn name(self) -> &'static str {
        match self {
            Clock::Compositor(_) => "DCompositionWaitForCompositorClock",
            Clock::DwmFlush => "DwmFlush",
        }
    }

    /// Blocks until the next composition frame (bounded so `stop` is noticed).
    fn wait(self) {
        const WAIT_FAILED: u32 = 0xFFFF_FFFF;
        match self {
            Clock::Compositor(f) => {
                if unsafe { f(0, std::ptr::null(), 100) } == WAIT_FAILED {
                    std::thread::sleep(Duration::from_millis(16));
                }
            }
            Clock::DwmFlush => {
                // Fails while composition is off (e.g. minimized / locked screen).
                if unsafe { DwmFlush() }.is_err() {
                    std::thread::sleep(Duration::from_millis(16));
                }
            }
        }
    }
}

impl Pacer {
    /// Starts the pacing thread; it posts `msg` to `hwnd` once per vblank while active.
    pub fn start(hwnd: HWND, msg: u32) -> Self {
        let flags = Arc::new(Flags::default());
        let f = flags.clone();
        let hwnd_raw = hwnd.0 as isize;
        let clock = Clock::detect();
        tracing::info!(reloj = clock.name(), "ritmo de fotogramas alineado con vsync");
        let epoch = Instant::now();
        let thread = std::thread::Builder::new()
            .name("sl-vsync".into())
            .spawn(move || {
                while !f.stop.load(Ordering::Acquire) {
                    if !f.active.load(Ordering::Acquire) {
                        std::thread::park_timeout(Duration::from_millis(250));
                        continue;
                    }
                    clock.wait();
                    let now = epoch.elapsed().as_millis() as u64;
                    // A tick that was never acknowledged (lost while the UI thread
                    // was busy) must not stop the pacer forever.
                    if f.pending.load(Ordering::Acquire)
                        && now.saturating_sub(f.posted_at.load(Ordering::Acquire)) > STALL_MS
                    {
                        f.pending.store(false, Ordering::Release);
                    }
                    if f.active.load(Ordering::Acquire) && !f.pending.swap(true, Ordering::AcqRel) {
                        f.posted_at.store(now, Ordering::Release);
                        let hwnd = HWND(hwnd_raw as *mut _);
                        if unsafe { PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0)) }.is_err() {
                            f.pending.store(false, Ordering::Release);
                        }
                    }
                }
            })
            .ok();
        Self { flags, thread }
    }

    /// Turns ticking on/off (cheap; call whenever demand may have changed).
    pub fn set_active(&self, on: bool) {
        if self.flags.active.swap(on, Ordering::AcqRel) != on
            && on
            && let Some(t) = &self.thread
        {
            t.thread().unpark();
        }
    }

    /// The UI thread handled the tick: the next vblank may post again.
    pub fn ack(&self) {
        self.flags.pending.store(false, Ordering::Release);
    }

    pub fn stop(&mut self) {
        self.flags.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

impl Drop for Pacer {
    fn drop(&mut self) {
        self.stop();
    }
}
