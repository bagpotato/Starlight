//! Platform layer of the shell. Each platform module exposes the same facade, used
//! by the shared code (`bridge`, `widget_host`, ...):
//!
//! | Item          | Meaning                                                         |
//! |---------------|-----------------------------------------------------------------|
//! | `Engine`      | the `sl_engine::HostEngine` of the platform                     |
//! | `Window`      | main window controls (minimize, maximize, close, drag, regions) |
//! | `Waker`       | `Send + Sync` handle that makes the UI thread pump queued work  |
//! | `Router`      | input routing state (focus, overlay hit regions)               |
//! | `PickerOwner` | what a native file picker needs to be modal to the window       |
//! | `picker`      | `pick` / `pick_titled`, blocking, called from a worker thread   |
//! | `sysinfo`     | `geolocate`, `sample_cpu_times`, `read_memory` for widgets      |
//! | `early_init`, `startup`, `run`, `fatal` | process lifecycle used by `main` |
//!
//! * `win32/` — Win32 + WebView2 + DirectComposition.
//! * `linux/` — GTK 4 + WebKitGTK 6.

#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub use win32::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("Starlight supports Windows and Linux only");
