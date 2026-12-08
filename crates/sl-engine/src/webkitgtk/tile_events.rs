//! WebKit signals of a web tile -> contract events / engine work.
//!
//! Same policy as the WebView2 engine (`crate::policy`):
//! * top-level navigations: `http(s)` and `about:blank` only; anything else is
//!   cancelled and reported as `tile.navigationBlocked` (`scheme`, or
//!   `externalScheme` for `mailto:`, `tel:`, app protocols...);
//! * subframes: web pages plus `about:`/`data:`/`blob:`;
//! * popups become `tile.newWindow` (a new card in the opener's profile), only when
//!   user-initiated and rate-limited ([`PopupLimiter`]);
//! * permissions wait for the UI's answer (`tile.permission` -> `tile.permissionResponse`).
//!
//! Handlers never borrow the engine: they push [`Internal`] items (tagged with the
//! tile generation) and the engine processes them in `pump`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Instant;

use sl_ipc::{
    BlockedReason, ContextMenuKind, Event, LoadState, PermissionKind, SecurityState, TileAudio, TileCrashed,
    TileFocusChanged, TileFullscreen, TileLoadState, TileNavState, TileNavigationBlocked, TileNewWindow, TileSecurity,
    TileTitle, TileUrl,
};
use webkit6::prelude::*;
use webkit6::{gtk, PolicyDecisionType};

use super::{Internal, Shared};
use crate::host::HostNotice;
use crate::policy::{PopupLimiter, origin_of, security_of, subframe_allowed, top_level_allowed, valid_url};

/// Per-tile state shared by the signal handlers.
pub struct TileCtx {
    pub shared: Weak<Shared>,
    pub id: String,
    pub generation: u64,
    pub profile_id: Option<String>,
    pub private: bool,
    popups: RefCell<PopupLimiter>,
    /// A TLS error was reported for the current navigation.
    cert_error: Cell<bool>,
    /// The current navigation failed (reported as `success: false`).
    failed: Cell<bool>,
    /// Last pointer position over the page (view px), for context menus.
    pub pointer: Cell<(f64, f64)>,
}

impl TileCtx {
    pub fn new(shared: &Rc<Shared>, id: &str, generation: u64, profile_id: Option<String>, private: bool) -> Rc<Self> {
        Rc::new(Self {
            shared: Rc::downgrade(shared),
            id: id.to_owned(),
            generation,
            profile_id,
            private,
            popups: RefCell::new(PopupLimiter::default()),
            cert_error: Cell::new(false),
            failed: Cell::new(false),
            pointer: Cell::new((0.0, 0.0)),
        })
    }

    /// Queues work that only applies while this tile generation exists.
    pub fn push(&self, item: Internal) {
        if let Some(s) = self.shared.upgrade() {
            s.push(Internal::FromTile { id: self.id.clone(), generation: self.generation, item: Box::new(item) });
        }
    }

    fn emit(&self, e: Event) {
        self.push(Internal::Notice(HostNotice::Event(e)));
    }

    fn id(&self) -> String {
        self.id.clone()
    }

    fn blocked(&self, url: String, reason: BlockedReason) {
        tracing::info!(tile = %self.id, ?reason, url = %url.chars().take(200).collect::<String>(), "navegación bloqueada");
        self.emit(Event::TileNavigationBlocked(TileNavigationBlocked { id: self.id(), url, reason }));
    }
}

fn load(id: &str, state: LoadState, progress: Option<f64>) -> Event {
    Event::TileLoadState(TileLoadState { id: id.to_owned(), state, progress })
}

/// Schemes that belong to other applications (handed to the OS by other browsers).
fn is_external_scheme(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else { return false };
    let s = scheme.to_ascii_lowercase();
    let internal = ["http", "https", "about", "data", "blob", "file", "javascript", "starlight", "ftp", "view-source", "webkit"];
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) && !internal.contains(&s.as_str())
}

/// Security indicator of the committed page, from its URL and TLS state.
fn security_now(c: &TileCtx, view: &webkit6::WebView) -> SecurityState {
    let url = view.uri().map(|u| u.to_string()).unwrap_or_default();
    let tls_bad = url.to_ascii_lowercase().starts_with("https:")
        && view.tls_info().is_some_and(|(_, flags)| !flags.is_empty());
    security_of(&url, c.cert_error.get() || tls_bad)
}

fn emit_nav_state(c: &TileCtx, view: &webkit6::WebView) {
    c.emit(Event::TileNavState(TileNavState { id: c.id(), can_back: view.can_go_back(), can_forward: view.can_go_forward() }));
}

fn emit_audio(c: &TileCtx, view: &webkit6::WebView) {
    c.emit(Event::TileAudio(TileAudio { id: c.id(), playing: view.is_playing_audio(), muted: view.is_muted() }));
}

fn permission_kind(req: &webkit6::PermissionRequest) -> Option<PermissionKind> {
    if req.is::<webkit6::GeolocationPermissionRequest>() {
        return Some(PermissionKind::Geolocation);
    }
    if req.is::<webkit6::NotificationPermissionRequest>() {
        return Some(PermissionKind::Notifications);
    }
    if let Some(m) = req.downcast_ref::<webkit6::UserMediaPermissionRequest>() {
        return Some(if m.is_for_video_device() { PermissionKind::Camera } else { PermissionKind::Microphone });
    }
    if req.is::<webkit6::ClipboardPermissionRequest>() {
        return Some(PermissionKind::ClipboardRead);
    }
    if req.is::<webkit6::DeviceInfoPermissionRequest>() {
        return Some(PermissionKind::OtherSensors);
    }
    if req.is::<webkit6::PointerLockPermissionRequest>() || req.is::<webkit6::MediaKeySystemPermissionRequest>() {
        return Some(PermissionKind::Unknown);
    }
    // Storage access for third parties and anything new: deny without asking.
    None
}

fn context_menu_kind(hit: &webkit6::HitTestResult) -> (ContextMenuKind, Option<String>, Option<String>) {
    let s = |v: Option<webkit6::glib::GString>| v.map(|v| v.to_string());
    if hit.context_is_link() {
        return (ContextMenuKind::Link, s(hit.link_uri()), s(hit.image_uri()));
    }
    if hit.context_is_image() {
        return (ContextMenuKind::Image, None, s(hit.image_uri()));
    }
    if hit.context_is_media() {
        let src = s(hit.media_uri());
        let video = src.as_deref().is_some_and(|u| {
            let l = u.to_ascii_lowercase();
            [".mp4", ".webm", ".mkv", ".mov", ".m3u8", "video"].iter().any(|e| l.contains(e))
        });
        return (if video { ContextMenuKind::Video } else { ContextMenuKind::Audio }, None, src);
    }
    if hit.context_is_selection() {
        return (ContextMenuKind::Selection, None, None);
    }
    (ContextMenuKind::Page, None, None)
}

/// Wires every signal of a tile webview.
pub fn register(view: &webkit6::WebView, ctx: &Rc<TileCtx>) {
    // ---- title / url
    let c = ctx.clone();
    view.connect_title_notify(move |v| {
        if let Some(title) = v.title().map(|t| t.to_string()).filter(|t| !t.is_empty()) {
            c.emit(Event::TileTitle(TileTitle { id: c.id(), title }));
        }
    });
    let c = ctx.clone();
    view.connect_uri_notify(move |v| {
        let Some(url) = v.uri().map(|u| u.to_string()) else { return };
        if let Some(s) = c.shared.upgrade() {
            s.adblock_source_changed(&c.id, &url);
        }
        c.emit(Event::TileSecurity(TileSecurity { id: c.id(), state: security_now(&c, v) }));
        c.emit(Event::TileUrl(TileUrl { id: c.id(), url }));
        emit_nav_state(&c, v);
    });

    // ---- load state + top-level URL policy
    let c = ctx.clone();
    view.connect_load_changed(move |v, ev| {
        use webkit6::LoadEvent as L;
        match ev {
            L::Started => {
                let url = v.uri().map(|u| u.to_string()).unwrap_or_default();
                if !url.is_empty() && !top_level_allowed(&url) {
                    v.stop_loading();
                    let reason = if is_external_scheme(&url) { BlockedReason::ExternalScheme } else { BlockedReason::Scheme };
                    c.blocked(url, reason);
                    return;
                }
                c.cert_error.set(false);
                c.failed.set(false);
                if let Some(s) = c.shared.upgrade() {
                    s.adblock_navigation_starting(&c.id, &url);
                }
                c.emit(load(&c.id, LoadState::Loading, Some(0.1)));
            }
            L::Committed => {
                c.emit(Event::TileSecurity(TileSecurity { id: c.id(), state: security_now(&c, v) }));
                emit_nav_state(&c, v);
                c.push(Internal::Cosmetic { id: c.id() });
            }
            L::Finished => {
                c.emit(load(&c.id, LoadState::Complete, None));
                emit_nav_state(&c, v);
                c.push(Internal::Cosmetic { id: c.id() });
                let url = v.uri().map(|u| u.to_string()).unwrap_or_default();
                let title = v.title().map(|t| t.to_string()).filter(|t| !t.is_empty());
                c.push(Internal::Notice(HostNotice::Navigated { id: c.id(), url, title, success: !c.failed.get() }));
            }
            _ => {}
        }
    });
    let c = ctx.clone();
    view.connect_estimated_load_progress_notify(move |v| {
        if v.is_loading() {
            let p = v.estimated_load_progress().clamp(0.1, 0.99);
            c.emit(load(&c.id, LoadState::Loading, Some((p * 100.0).round() / 100.0)));
        }
    });
    let c = ctx.clone();
    view.connect_load_failed(move |_, _, _, err| {
        // Cancelled loads (a new navigation, `stop`, a blocked URL) are not failures.
        if !err.matches(webkit6::NetworkError::Cancelled) {
            c.failed.set(true);
        }
        false
    });
    let c = ctx.clone();
    view.connect_load_failed_with_tls_errors(move |_, _, _, _| {
        c.cert_error.set(true);
        c.failed.set(true);
        c.emit(Event::TileSecurity(TileSecurity { id: c.id(), state: SecurityState::Error }));
        false // WebKit shows its error page
    });

    // ---- navigation policy (frames) + downloads
    let c = ctx.clone();
    view.connect_decide_policy(move |_, decision, kind| match kind {
        PolicyDecisionType::NavigationAction => {
            let uri = decision
                .downcast_ref::<webkit6::NavigationPolicyDecision>()
                .and_then(|d| d.navigation_action())
                .and_then(|a| a.request())
                .and_then(|r| r.uri())
                .map(|u| u.to_string())
                .unwrap_or_default();
            // Top level and subframes share this signal; anything a subframe may load
            // passes here and the top level is re-checked in `load-changed(Started)`.
            if subframe_allowed(&uri) {
                return false;
            }
            decision.ignore();
            let reason = if is_external_scheme(&uri) { BlockedReason::ExternalScheme } else { BlockedReason::Scheme };
            c.blocked(uri, reason);
            true
        }
        PolicyDecisionType::Response => {
            let Some(r) = decision.downcast_ref::<webkit6::ResponsePolicyDecision>() else { return false };
            if r.is_main_frame_main_resource() && !r.is_mime_type_supported() {
                decision.download();
                return true;
            }
            false
        }
        _ => false,
    });

    // ---- new windows -> new card in the opener's profile
    let c = ctx.clone();
    view.connect_create(move |_, action| {
        let url = action.request().and_then(|r| r.uri()).map(|u| u.to_string()).unwrap_or_default();
        let user = action.is_user_gesture();
        if !valid_url(&url) || url.eq_ignore_ascii_case("about:blank") {
            c.blocked(url, BlockedReason::Scheme);
        } else if !c.popups.borrow_mut().allow(user, Instant::now()) {
            c.blocked(url, BlockedReason::Popup);
        } else {
            c.emit(Event::TileNewWindow(TileNewWindow {
                opener_id: c.id(),
                url,
                profile_id: c.profile_id.clone(),
                private: c.private,
            }));
        }
        None::<gtk::Widget>
    });

    // ---- permissions (answered later by the UI)
    let c = ctx.clone();
    view.connect_permission_request(move |v, req| {
        let Some(kind) = permission_kind(req) else {
            req.deny();
            return true;
        };
        let origin = v.uri().map(|u| origin_of(&u)).unwrap_or_else(|| "null".into());
        c.push(Internal::Permission { id: c.id(), request: req.clone(), kind, origin });
        true
    });

    // ---- context menu -> the UI draws its own
    let c = ctx.clone();
    view.connect_context_menu(move |v, _menu, hit| {
        let (kind, link, src) = context_menu_kind(hit);
        let local = c.pointer.get();
        if kind == ContextMenuKind::Selection {
            // The selected text is not part of the hit test: ask the page (isolated world).
            let c2 = c.clone();
            v.evaluate_javascript(
                "String(window.getSelection ? window.getSelection() : '').slice(0, 4096)",
                Some("starlight-host"),
                None,
                None::<&webkit6::gio::Cancellable>,
                move |r| {
                    let selection = r.ok().map(|v| v.to_str().to_string()).filter(|s| !s.is_empty());
                    c2.push(Internal::ContextMenu { id: c2.id(), local, kind, link: None, src: None, selection });
                },
            );
        } else {
            c.push(Internal::ContextMenu { id: c.id(), local, kind, link, src, selection: None });
        }
        true
    });

    // ---- favicon (served to the UI as starlight://favicon/...)
    let c = ctx.clone();
    view.connect_favicon_notify(move |v| {
        let Some(tex) = v.favicon() else { return };
        let png = tex.save_to_png_bytes().to_vec();
        if !png.is_empty() && png.len() as u64 <= super::MAX_FAVICON {
            c.push(Internal::Favicon { id: c.id(), png });
        }
    });

    // ---- audio
    let c = ctx.clone();
    view.connect_is_playing_audio_notify(move |v| emit_audio(&c, v));
    let c = ctx.clone();
    view.connect_is_muted_notify(move |v| emit_audio(&c, v));

    // ---- fullscreen (the window also goes fullscreen; the UI enters focus mode)
    let c = ctx.clone();
    view.connect_enter_fullscreen(move |_| {
        c.emit(Event::TileFullscreen(TileFullscreen { id: c.id(), on: true }));
        false
    });
    let c = ctx.clone();
    view.connect_leave_fullscreen(move |_| {
        c.emit(Event::TileFullscreen(TileFullscreen { id: c.id(), on: false }));
        false
    });

    // ---- crashes
    let c = ctx.clone();
    view.connect_web_process_terminated(move |_, reason| {
        use webkit6::WebProcessTerminationReason as R;
        let reason = match reason {
            R::ExceededMemoryLimit => "memory",
            R::TerminatedByApi => "terminated",
            _ => "crashed",
        };
        tracing::warn!(tile = %c.id, reason, "el proceso web de la tarjeta terminó");
        c.emit(Event::TileCrashed(TileCrashed { id: c.id(), reason: reason.to_owned() }));
    });

    // ---- focus + pointer position
    let focus = gtk::EventControllerFocus::new();
    let c = ctx.clone();
    focus.connect_enter(move |_| c.emit(Event::TileFocusChanged(TileFocusChanged { id: Some(c.id()) })));
    let c = ctx.clone();
    focus.connect_leave(move |_| {
        c.emit(Event::TileFocusChanged(TileFocusChanged { id: None }));
        c.push(Internal::Notice(HostNotice::TileLostFocus(c.id())));
    });
    view.add_controller(focus);
    let motion = gtk::EventControllerMotion::new();
    let c = ctx.clone();
    motion.connect_motion(move |_, x, y| c.pointer.set((x, y)));
    view.add_controller(motion);
    // A right click also moves the pointer for touchpads that skip motion events.
    let click = gtk::GestureClick::new();
    click.set_button(3);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let c = ctx.clone();
    click.connect_pressed(move |_, _, x, y| c.pointer.set((x, y)));
    view.add_controller(click);
}

#[cfg(test)]
mod tests {
    use super::is_external_scheme;

    #[test]
    fn external_schemes() {
        for s in ["mailto:a@b.c", "tel:123", "magnet:?xt=1", "zoommtg://x", "ms-settings:display"] {
            assert!(is_external_scheme(s), "{s}");
        }
        for s in ["https://a", "http://a", "about:blank", "data:text/plain,x", "file:///x", "javascript:1", "noscheme"] {
            assert!(!is_external_scheme(s), "{s}");
        }
    }
}
