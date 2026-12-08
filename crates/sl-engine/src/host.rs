//! Platform-neutral host contract: what the shell (bridge, hosts) needs from a web
//! engine beyond [`TileEngine`], plus the types it exchanges with it.
//!
//! Implementations:
//! * Windows — [`crate::webview2_composition::Wv2Engine`] (WebView2 + DirectComposition).
//! * Linux — [`crate::webkitgtk::GtkEngine`] (WebKitGTK 6 + GTK 4).
//!
//! Anything the bridge calls on the engine must be declared here, so a missing piece
//! on one platform is a compile error instead of a silent divergence.

use std::time::Duration;

use sl_ipc::{BrowserExtensionInfo, Event, PermissionDecision, UiLayer};

use crate::{Completion, EngineError, Result, TileEngine, TileId};

/// What receives input / owns a cursor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InputTarget {
    Ui(UiLayer),
    Tile(TileId),
}

/// Output of the engine's `pump` for the shell.
#[derive(Debug)]
pub enum HostNotice {
    /// Contract event to broadcast to both UI webviews.
    Event(Event),
    /// Raw JSON from a UI webview whose origin was verified.
    UiMessage { layer: UiLayer, json: String },
    CursorChanged(InputTarget),
    /// A top-level navigation finished (for the history; not a contract event).
    Navigated { id: TileId, url: String, title: Option<String>, success: bool },
    /// A tile's webview lost keyboard focus (keeps the input router in sync).
    TileLostFocus(TileId),
}

/// Drag & drop phase forwarded to a webview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOp {
    Enter,
    Over,
    Leave,
    Drop,
}

/// A browsing profile: its name (`None` = the default profile) and private flag.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProfileKey {
    pub name: Option<String>,
    pub private: bool,
}

/// What to clear from a profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClearKinds {
    pub cookies: bool,
    pub cache: bool,
    pub history: bool,
    pub downloads: bool,
    /// Site settings (permissions, zoom...).
    pub settings: bool,
}

/// One operation on a profile. Every completion is called exactly once, on the UI thread.
pub enum ProfileOp {
    ListExtensions(Completion<Vec<BrowserExtensionInfo>>),
    AddExtension { folder: String, done: Completion<BrowserExtensionInfo> },
    SetExtensionEnabled { id: String, enabled: bool, done: Completion<()> },
    RemoveExtension { id: String, done: Completion<()> },
    /// `range_ms` = `(from, to)` in ms since the epoch; `None` = all time.
    ClearData { kinds: ClearKinds, range_ms: Option<(i64, i64)>, done: Completion<()> },
    /// Marks the profile for deletion: its webviews close and its data folder is removed.
    Delete { done: Completion<()> },
}

impl ProfileOp {
    /// Completes the operation with `e`.
    pub fn fail(self, e: EngineError) {
        match self {
            Self::ListExtensions(d) => d(Err(e)),
            Self::AddExtension { done, .. } => done(Err(e)),
            Self::SetExtensionEnabled { done, .. }
            | Self::RemoveExtension { done, .. }
            | Self::ClearData { done, .. }
            | Self::Delete { done } => done(Err(e)),
        }
    }
}

/// Maps a contract profile id to its engine key (`None` = default profile).
pub fn profile_key(profile_id: Option<&str>, private: bool) -> Result<ProfileKey> {
    let name = crate::policy::profile_name(profile_id).map_err(EngineError::bad_params)?;
    Ok(ProfileKey { name, private })
}

/// At most one `tile.blockedCount` burst per this interval.
pub const BLOCKED_COUNT_INTERVAL: Duration = Duration::from_millis(500);

/// The engine surface used by the shell (bridge, hosts, app loop), on top of
/// [`TileEngine`]. All calls happen on the UI thread.
pub trait HostEngine: TileEngine {
    /// Device pixels per CSS pixel of the window.
    fn dpr(&self) -> f64;
    /// Starts creating both UI webviews (ready after a few pumps).
    fn create_ui(&mut self) -> Result<()>;
    /// Posts one JSON message to a UI webview (`message` event in the page).
    fn post_to_ui(&self, layer: UiLayer, json: &str) -> Result<()>;
    fn focus_ui(&self, layer: UiLayer) -> Result<()>;
    /// Focus mode on/off (`Esc` reserved while on). With `animate = Some((id, d))`
    /// the next frame that moves tile `id` is animated over `d`.
    fn set_focus_mode(&mut self, on: bool, animate: Option<(TileId, Duration)>);
    fn focus_mode(&self) -> bool;
    /// Extra reserved shortcuts registered by the UI (`shell.setReservedKeys`).
    fn set_reserved_keys(&self, combos: Vec<crate::keys::Combo>);
    fn reserved_keys(&self) -> Vec<crate::keys::Combo>;
    /// Play / pause the page's media.
    fn media_command(&self, id: &str, play: bool) -> Result<()>;
    /// The tile that raised permission request `request_id`, if still pending.
    fn permission_tile(&self, request_id: u64) -> Option<&str>;
    fn permission_response(&mut self, tile: Option<&str>, request_id: u64, decision: PermissionDecision) -> Result<()>;
    /// Runs `op` on a profile; the completion reports the result.
    fn profile_op(&mut self, profile_id: Option<&str>, private: bool, op: ProfileOp);
    /// Drains the work queued by engine callbacks.
    fn pump(&mut self) -> Vec<HostNotice>;
    /// Animation step (one display frame).
    fn tick(&mut self) -> Result<()>;
    fn animating(&self) -> bool;
    fn blocked_counts_pending(&self) -> bool;
    fn flush_blocked_counts(&mut self) -> Vec<HostNotice>;
    /// Closes every webview (idempotent).
    fn shutdown(&mut self);
}
