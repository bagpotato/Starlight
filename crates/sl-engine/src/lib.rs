//! `TileEngine`: the boundary between Starlight and the web engine (PLAN.md §4.2).
//!
//! Module map:
//!
//! | Module                  | Platform | Role                                              |
//! |-------------------------|----------|---------------------------------------------------|
//! | [`host`]                | all      | `HostEngine` contract + types shared with the shell |
//! | [`geometry`], [`keys`], [`policy`], [`resources`], [`paths`] | all | pure logic |
//! | `composition`, `webview2_composition` | Windows | WebView2 + DirectComposition (`Wv2Engine`) |
//! | `webkitgtk`             | Linux    | WebKitGTK 6 + GTK 4 (`GtkEngine`)                 |
//!
//! Threading: everything runs on the window's UI thread. Engine callbacks never
//! borrow the engine; they push into an internal queue and wake the shell, which
//! then calls [`host::HostEngine::pump`].

pub mod cosmetic;
pub mod geometry;
pub mod host;
pub mod keys;
pub mod paths;
pub mod policy;
pub mod resources;

#[cfg(windows)]
pub mod composition;
#[cfg(windows)]
pub mod webview2_composition;
#[cfg(target_os = "linux")]
pub mod webkitgtk;

pub use host::{HostEngine, HostNotice, InputTarget};

pub use sl_ipc::{FindResult, Nav, NavAction, PermissionDecision, Rect, TileGeometry, UiLayer};

/// CardId of a web card.
pub type TileId = String;

/// Options to create a tile.
#[derive(Debug, Clone, Default)]
pub struct TileOpts {
    pub url: String,
    pub profile_id: Option<String>,
    pub private: bool,
}

/// Size in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub w: u32,
    pub h: u32,
}

/// Input forwarded to a page. Coordinates are **physical px relative to the
/// window client area**; the engine maps them to the page's local space
/// (taking offset, scale and resize-stretch into account).
#[derive(Debug, Clone, Copy)]
pub enum InputEvent {
    /// `kind` is the Win32 mouse message (`WM_MOUSEMOVE`, `WM_LBUTTONDOWN`, ...,
    /// `WM_MOUSELEAVE`), which is numerically identical to `COREWEBVIEW2_MOUSE_EVENT_KIND`.
    Mouse { kind: u32, virtual_keys: u32, mouse_data: u32, x: f64, y: f64 },
    /// A `WM_POINTER*` message (touch / pen). `client_origin` is the screen position
    /// of the client area's (0,0), needed to map the pointer's screen coordinates.
    Pointer { kind: PointerKind, pointer_id: u32, client_origin: (i32, i32) },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Activate,
    Down,
    Enter,
    Leave,
    Up,
    Update,
}

#[derive(Debug, Clone)]
pub struct FindQuery {
    pub query: String,
    pub forward: bool,
    pub match_case: bool,
}

/// A captured PNG served at `url` (`starlight://snapshot/<id>/<n>.png`).
#[derive(Debug, Clone)]
pub struct SnapshotHandle {
    pub url: String,
}

/// Error with a contract error code (`sl_ipc::codes`).
#[derive(Debug, Clone)]
pub struct EngineError {
    pub code: &'static str,
    pub message: String,
}

impl EngineError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
    pub fn not_found(_id: &str) -> Self {
        Self::new(sl_ipc::codes::NOT_FOUND, "no existe la tarjeta")
    }
    pub fn not_ready(_id: &str) -> Self {
        Self::new(sl_ipc::codes::NOT_READY, "la tarjeta todavía se está creando")
    }
    pub fn bad_params(message: impl Into<String>) -> Self {
        Self::new(sl_ipc::codes::BAD_PARAMS, message)
    }
    pub fn unsupported(what: &str) -> Self {
        Self::new(sl_ipc::codes::UNSUPPORTED, format!("{what} no está disponible en este motor web"))
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for EngineError {}

#[cfg(windows)]
impl From<windows::core::Error> for EngineError {
    /// COM/HRESULT details only go to the log; the UI gets a generic message.
    fn from(e: windows::core::Error) -> Self {
        tracing::warn!("error de WebView2/COM: {e} ({:?})", e.code());
        Self::new(sl_ipc::codes::INTERNAL, "error interno del motor web")
    }
}

impl From<EngineError> for sl_ipc::RpcError {
    fn from(e: EngineError) -> Self {
        sl_ipc::RpcError::new(e.code, e.message)
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Completion for asynchronous operations (called exactly once, on the UI thread).
pub type Completion<T> = Box<dyn FnOnce(Result<T>)>;

/// Web engine boundary (PLAN.md §4.2). `find` and `snapshot` are asynchronous in
/// WebView2, so they take a completion; `resume` and `hit_test` were added for the
/// contract's `tile.resume` and the input router (see docs/contract-changes.md).
pub trait TileEngine {
    /// url, profile, private.
    fn create(&mut self, id: TileId, opts: TileOpts) -> Result<()>;
    /// url | back | forward | reload | stop.
    fn navigate(&mut self, id: &str, nav: Nav) -> Result<()>;
    /// rect, radius, scale, z, visible — one `Commit()`.
    fn apply_frame(&mut self, frame: &[TileGeometry]) -> Result<()>;
    /// Real `put_Bounds` (physical px).
    fn resize(&mut self, id: &str, size: Size) -> Result<()>;
    fn send_input(&mut self, id: &str, input: InputEvent) -> Result<()>;
    fn focus(&mut self, id: &str) -> Result<()>;
    /// Thumbnails for suspended tiles.
    fn snapshot(&mut self, id: &str, done: Completion<SnapshotHandle>) -> Result<()>;
    fn set_muted(&mut self, id: &str, muted: bool) -> Result<()>;
    fn set_zoom(&mut self, id: &str, factor: f64) -> Result<()>;
    fn find(&mut self, id: &str, q: FindQuery, done: Completion<FindResult>) -> Result<()>;
    fn print(&mut self, id: &str) -> Result<()>;
    fn devtools(&mut self, id: &str) -> Result<()>;
    /// TrySuspend / release.
    fn suspend(&mut self, id: &str) -> Result<()>;
    fn resume(&mut self, id: &str) -> Result<()>;
    fn destroy(&mut self, id: &str) -> Result<()>;
    /// Topmost visible tile whose rounded content area contains the point
    /// (physical client px).
    fn hit_test(&self, x: f64, y: f64) -> Option<TileId>;
}
