//! WebView2 event handlers of a web tile -> contract events (§3).
//!
//! Handlers never touch the engine: they read what they need from the event
//! args and push into the shared queue through a [`TileCtx`], which tags every
//! item with the tile's id and *generation*. The engine drops items whose tile
//! was destroyed (or re-created) in the meantime, so late events of a closed
//! tile never reach the UI or the store (audit S5).
//!
//! Handlers never capture the webview they are registered on (they use the
//! `sender` argument), so there are no COM reference cycles.
//!
//! Navigation policy (audit S1/S6): top-level navigations only to `http(s)`
//! (and `about:blank`), subframes never to `file:`/`edge:`/..., popups only on a
//! user gesture and rate limited, external protocols blocked; the security
//! indicator keeps a per-navigation certificate-error flag.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use sl_ipc::{
    BlockedReason, ContextMenuKind, DownloadProgress, DownloadState, Event, LoadState, PermissionKind, SecurityState,
    ShellKeys, TileAudio, TileCrashed, TileFocusChanged, TileFullscreen, TileLoadState, TileNavState,
    TileNavigationBlocked, TileNewWindow, TileSecurity, TileTitle, TileUrl,
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::core::Interface;

use super::tile::Live;
use super::util::{get, get_bool, get_string};
use super::{HostNotice, InputTarget, Internal, Shared};
use crate::keys::{Mods, reserved_combo};
use crate::policy::{PopupLimiter, origin_of, security_of, subframe_allowed, top_level_allowed, valid_url};
use crate::TileId;

/// What every handler of one tile shares.
pub(crate) struct TileCtx {
    pub(super) shared: Rc<Shared>,
    pub(super) id: TileId,
    generation: u64,
    profile_id: Option<String>,
    private: bool,
    /// A certificate error was reported for the current top-level navigation.
    cert_error: Cell<bool>,
    popups: RefCell<PopupLimiter>,
    /// Ad blocker: URI of the pending top-level navigation (main-frame detection).
    pub(super) pending_nav: RefCell<Option<String>>,
    /// Ad blocker: the tile's top-level URL (source of third-party checks / allowlist).
    pub(super) top_url: RefCell<String>,
    /// Ad blocker: cosmetic CSS for the document being loaded.
    pub(super) pending_css: RefCell<Option<String>>,
}

impl TileCtx {
    pub(crate) fn new(shared: Rc<Shared>, id: &str, generation: u64, profile_id: Option<String>, private: bool) -> Rc<Self> {
        Rc::new(Self {
            shared,
            id: id.to_owned(),
            generation,
            profile_id,
            private,
            cert_error: Cell::new(false),
            popups: RefCell::new(PopupLimiter::default()),
            pending_nav: RefCell::new(None),
            top_url: RefCell::new(String::new()),
            pending_css: RefCell::new(None),
        })
    }

    pub(super) fn push(&self, item: Internal) {
        self.shared.push(Internal::FromTile { id: self.id.clone(), generation: self.generation, item: Box::new(item) });
    }

    fn emit(&self, e: Event) {
        self.push(Internal::Notice(HostNotice::Event(e)));
    }

    fn blocked(&self, url: String, reason: BlockedReason) {
        tracing::info!(tile = %self.id, %url, ?reason, "navegación bloqueada");
        self.emit(Event::TileNavigationBlocked(TileNavigationBlocked { id: self.id.clone(), url, reason }));
    }

    fn id(&self) -> String {
        self.id.clone()
    }
}

pub(crate) fn register(live: &Live, ctx: &Rc<TileCtx>, env: &ICoreWebView2Environment) -> windows::core::Result<()> {
    let wv = &live.wv;
    let mut token = 0i64;
    unsafe {
        // ---- title
        let c = ctx.clone();
        wv.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let title = get_string(|p| wv.DocumentTitle(p))?;
                    c.emit(Event::TileTitle(TileTitle { id: c.id(), title }));
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- url + security (scheme + exact host + per-navigation cert flag)
        let c = ctx.clone();
        wv.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let url = get_string(|p| wv.Source(p))?;
                    c.adblock_source_changed(&url);
                    let state = security_of(&url, c.cert_error.get());
                    c.emit(Event::TileSecurity(TileSecurity { id: c.id(), state }));
                    c.emit(Event::TileUrl(TileUrl { id: c.id(), url }));
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- top-level navigation policy + load state
        let c = ctx.clone();
        wv.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let uri = get_string(|p| a.Uri(p))?;
                    if !top_level_allowed(&uri) {
                        a.SetCancel(true)?;
                        c.blocked(uri, BlockedReason::Scheme);
                        return Ok(());
                    }
                    c.adblock_navigation_starting(&uri);
                }
                c.cert_error.set(false);
                c.emit(load(&c.id, LoadState::Loading, Some(0.1)));
                Ok(())
            })),
            &mut token,
        )?;
        // ---- subframes: no file:/edge:/chrome:/custom protocols
        let c = ctx.clone();
        wv.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let uri = get_string(|p| a.Uri(p))?;
                    if !subframe_allowed(&uri) {
                        a.SetCancel(true)?;
                        c.blocked(uri, BlockedReason::Scheme);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        let c = ctx.clone();
        wv.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    c.adblock_inject(&wv);
                }
                c.emit(load(&c.id, LoadState::Loading, Some(0.5)));
                Ok(())
            })),
            &mut token,
        )?;
        if let Ok(wv2) = wv.cast::<ICoreWebView2_2>() {
            let c = ctx.clone();
            wv2.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(wv) = sender {
                        c.adblock_inject(&wv);
                    }
                    c.emit(load(&c.id, LoadState::Loading, Some(0.8)));
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let c = ctx.clone();
        wv.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                c.adblock_navigation_completed();
                c.emit(load(&c.id, LoadState::Complete, None));
                if let Some(wv) = sender {
                    emit_nav_state(&c, &wv)?;
                    let success = match &args {
                        Some(a) => get_bool(|p| a.IsSuccess(p))?,
                        None => true,
                    };
                    let url = get_string(|p| wv.Source(p))?;
                    let title = get_string(|p| wv.DocumentTitle(p)).ok().filter(|t| !t.is_empty());
                    c.push(Internal::Notice(HostNotice::Navigated { id: c.id(), url, title, success }));
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- back/forward
        let c = ctx.clone();
        wv.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    emit_nav_state(&c, &wv)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- new window -> new card in the opener's profile (event + Handled)
        let c = ctx.clone();
        wv.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetHandled(true)?; // never a WebView2-owned popup window
                    let url = get_string(|p| a.Uri(p))?;
                    let user = get_bool(|p| a.IsUserInitiated(p)).unwrap_or(false);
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
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- permissions (deferred until the UI answers)
        let c = ctx.clone();
        wv.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let uri = get_string(|p| a.Uri(p))?;
                    let kind = get(|p| a.PermissionKind(p))?;
                    let deferral = a.GetDeferral()?;
                    c.push(Internal::Permission {
                        id: c.id(),
                        args: a,
                        deferral,
                        kind: permission_kind(kind),
                        origin: origin_of(&uri),
                    });
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- fullscreen
        let c = ctx.clone();
        wv.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let on = get_bool(|p| wv.ContainsFullScreenElement(p))?;
                    c.emit(Event::TileFullscreen(TileFullscreen { id: c.id(), on }));
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- crashes
        let c = ctx.clone();
        wv.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let reason = match args {
                    Some(a) => failure_reason(get(|p| a.ProcessFailedKind(p))?),
                    None => "unknown",
                };
                tracing::warn!(tile = %c.id, reason, "proceso de WebView2 caído");
                c.emit(Event::TileCrashed(TileCrashed { id: c.id(), reason: reason.to_owned() }));
                Ok(())
            })),
            &mut token,
        )?;

        register_optional(live, ctx)?;
        register_controller(live, ctx)?;
        super::adblock::register(live, ctx, env)?;
    }
    Ok(())
}

/// Events on newer interfaces; each is skipped (with a log) if the runtime lacks it.
unsafe fn register_optional(live: &Live, ctx: &Rc<TileCtx>) -> windows::core::Result<()> {
    let mut token = 0i64;
    unsafe {
        // ---- downloads (ICoreWebView2_4). Not generation-gated: a download may
        // outlive its tile; the shell remembers the owner from the first event.
        if let Ok(wv4) = live.wv.cast::<ICoreWebView2_4>() {
            let (s, tile) = (ctx.shared.clone(), ctx.id());
            wv4.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        a.SetHandled(true)?; // hide the default flyout; the UI shows progress
                        let op = a.DownloadOperation()?;
                        let n = s.next_download.get() + 1;
                        s.next_download.set(n);
                        // Unique across runs: it is also the sl-core download id.
                        track_download(&s, format!("dl-{}-{n}", s.run_id), &tile, &op)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        } else {
            tracing::info!("ICoreWebView2_4 no disponible: sin eventos de descarga");
        }

        // ---- audio (ICoreWebView2_8): the sender is used, never a captured clone.
        if let Ok(wv8) = live.wv.cast::<ICoreWebView2_8>() {
            let audio = |c: Rc<TileCtx>| {
                move |sender: Option<ICoreWebView2>, _| -> windows::core::Result<()> {
                    if let Some(w) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                        let playing = get_bool(|p| w.IsDocumentPlayingAudio(p))?;
                        let muted = get_bool(|p| w.IsMuted(p))?;
                        c.emit(Event::TileAudio(TileAudio { id: c.id(), playing, muted }));
                    }
                    Ok(())
                }
            };
            wv8.add_IsMutedChanged(&IsMutedChangedEventHandler::create(Box::new(audio(ctx.clone()))), &mut token)?;
            wv8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(audio(ctx.clone()))),
                &mut token,
            )?;
        }

        // ---- custom context menu (ICoreWebView2_11)
        if let Ok(wv11) = live.wv.cast::<ICoreWebView2_11>() {
            let c = ctx.clone();
            wv11.add_ContextMenuRequested(
                &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        a.SetHandled(true)?;
                        let loc = get(|p| a.Location(p))?;
                        let t = a.ContextMenuTarget()?;
                        let link = if get_bool(|p| t.HasLinkUri(p))? { Some(get_string(|p| t.LinkUri(p))?) } else { None };
                        let src =
                            if get_bool(|p| t.HasSourceUri(p))? { Some(get_string(|p| t.SourceUri(p))?) } else { None };
                        let selection = if get_bool(|p| t.HasSelection(p))? {
                            Some(get_string(|p| t.SelectionText(p))?)
                        } else {
                            None
                        };
                        let kind = get(|p| t.Kind(p))?;
                        let kind = if link.is_some() {
                            ContextMenuKind::Link
                        } else {
                            match kind {
                                COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE => ContextMenuKind::Image,
                                COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_SELECTED_TEXT => ContextMenuKind::Selection,
                                COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_AUDIO => ContextMenuKind::Audio,
                                COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_VIDEO => ContextMenuKind::Video,
                                _ => ContextMenuKind::Page,
                            }
                        };
                        c.push(Internal::ContextMenu { id: c.id(), local: (loc.x, loc.y), kind, link, src, selection });
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }

        // ---- certificate errors (ICoreWebView2_14): sticky for this navigation
        if let Ok(wv14) = live.wv.cast::<ICoreWebView2_14>() {
            let c = ctx.clone();
            wv14.add_ServerCertificateErrorDetected(
                &ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, _| {
                    // Default action (cancel + error page) is kept; we only report it.
                    c.cert_error.set(true);
                    c.emit(Event::TileSecurity(TileSecurity { id: c.id(), state: SecurityState::Error }));
                    Ok(())
                })),
                &mut token,
            )?;
        }

        // ---- favicon (ICoreWebView2_15): sender, not a captured clone
        if let Ok(wv15) = live.wv.cast::<ICoreWebView2_15>() {
            let c = ctx.clone();
            wv15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                    // The UI's CSP blocks remote images, so the icon is fetched as
                    // PNG and served from `starlight://favicon/<id>/<n>.png`.
                    if let Some(w) = sender.and_then(|s| s.cast::<ICoreWebView2_15>().ok()) {
                        let c2 = c.clone();
                        let done = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
                            let png = hr.and_then(|_| stream.ok_or(windows::Win32::Foundation::E_POINTER.into()))
                                .and_then(|s| super::read_stream(&s, super::MAX_FAVICON));
                            match png {
                                Ok(png) if !png.is_empty() => c2.push(Internal::Favicon { id: c2.id(), png }),
                                Ok(_) => {}
                                Err(e) => tracing::debug!(tile = %c2.id, "favicon: {e}"),
                            }
                            Ok(())
                        }));
                        w.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }

        // ---- external protocols (ICoreWebView2_18): blocked by default
        if let Ok(wv18) = live.wv.cast::<ICoreWebView2_18>() {
            let c = ctx.clone();
            wv18.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        a.SetCancel(true)?;
                        let uri = get_string(|p| a.Uri(p)).unwrap_or_default();
                        c.blocked(uri, BlockedReason::ExternalScheme);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        } else {
            tracing::info!("ICoreWebView2_18 no disponible: protocolos externos según WebView2");
        }
    }
    Ok(())
}

/// Controller-level events: cursor, focus, reserved shortcuts.
unsafe fn register_controller(live: &Live, ctx: &Rc<TileCtx>) -> windows::core::Result<()> {
    let mut token = 0i64;
    unsafe {
        let c = ctx.clone();
        live.cc.add_CursorChanged(
            &CursorChangedEventHandler::create(Box::new(move |_, _| {
                c.push(Internal::Notice(HostNotice::CursorChanged(InputTarget::Tile(c.id()))));
                Ok(())
            })),
            &mut token,
        )?;

        let c = ctx.clone();
        live.ctrl.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                c.emit(Event::TileFocusChanged(TileFocusChanged { id: Some(c.id()) }));
                Ok(())
            })),
            &mut token,
        )?;
        let c = ctx.clone();
        live.ctrl.add_LostFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                c.push(Internal::Notice(HostNotice::TileLostFocus(c.id())));
                c.emit(Event::TileFocusChanged(TileFocusChanged { id: None }));
                Ok(())
            })),
            &mut token,
        )?;

        let c = ctx.clone();
        live.ctrl.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let kind = get(|p| a.KeyEventKind(p))?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                    return Ok(());
                }
                let vk = get(|p| a.VirtualKey(p))?;
                if let Some(combo) = reserved_combo(vk, current_mods(), c.shared.focus_mode.get(), &c.shared.custom_keys.borrow()) {
                    a.SetHandled(true)?;
                    let status = get(|p| a.PhysicalKeyStatus(p))?;
                    if !status.WasKeyDown.as_bool() {
                        c.emit(Event::ShellKeys(ShellKeys { combo }));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

pub fn current_mods() -> Mods {
    let down = |vk: u16| unsafe { GetKeyState(i32::from(vk)) } < 0;
    Mods { ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), alt: down(VK_MENU.0) }
}

fn load(id: &str, state: LoadState, progress: Option<f64>) -> Event {
    Event::TileLoadState(TileLoadState { id: id.to_owned(), state, progress })
}

fn emit_nav_state(c: &TileCtx, wv: &ICoreWebView2) -> windows::core::Result<()> {
    let can_back = get_bool(|p| unsafe { wv.CanGoBack(p) })?;
    let can_forward = get_bool(|p| unsafe { wv.CanGoForward(p) })?;
    c.emit(Event::TileNavState(TileNavState { id: c.id(), can_back, can_forward }));
    Ok(())
}

fn permission_kind(k: COREWEBVIEW2_PERMISSION_KIND) -> PermissionKind {
    match k {
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => PermissionKind::Camera,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => PermissionKind::Microphone,
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => PermissionKind::Geolocation,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => PermissionKind::Notifications,
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => PermissionKind::OtherSensors,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => PermissionKind::ClipboardRead,
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => PermissionKind::MultipleAutomaticDownloads,
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => PermissionKind::FileReadWrite,
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => PermissionKind::Autoplay,
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => PermissionKind::LocalFonts,
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => PermissionKind::MidiSystemExclusiveMessages,
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => PermissionKind::WindowManagement,
        _ => PermissionKind::Unknown,
    }
}

fn failure_reason(k: COREWEBVIEW2_PROCESS_FAILED_KIND) -> &'static str {
    match k {
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => "browserProcessExited",
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => "renderProcessExited",
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => "renderProcessUnresponsive",
        COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED => "frameRenderProcessExited",
        COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED => "gpuProcessExited",
        COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED => "utilityProcessExited",
        COREWEBVIEW2_PROCESS_FAILED_KIND_SANDBOX_HELPER_PROCESS_EXITED => "sandboxHelperProcessExited",
        _ => "unknown",
    }
}

const DOWNLOAD_EVENT_INTERVAL: Duration = Duration::from_millis(250);

/// Emits `download.progress` on start, at most 4 times/s while receiving, and on
/// every state change.
fn track_download(
    s: &Rc<Shared>,
    id: String,
    tile: &str,
    op: &ICoreWebView2DownloadOperation,
) -> windows::core::Result<()> {
    let snapshot = {
        let id = id.clone();
        let tile = tile.to_owned();
        move |op: &ICoreWebView2DownloadOperation| -> windows::core::Result<Event> {
            unsafe {
                let total = get(|p| op.TotalBytesToReceive(p))?;
                let state = match get(|p| op.State(p))? {
                    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => DownloadState::Completed,
                    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => DownloadState::Interrupted,
                    _ => DownloadState::InProgress,
                };
                Ok(Event::DownloadProgress(DownloadProgress {
                    id: id.clone(),
                    url: get_string(|p| op.Uri(p))?,
                    file: get_string(|p| op.ResultFilePath(p))?,
                    received: get(|p| op.BytesReceived(p))?.max(0) as u64,
                    total: (total > 0).then_some(total as u64),
                    state,
                    tile_id: Some(tile.clone()),
                }))
            }
        }
    };
    s.emit(snapshot(op)?);
    let mut token = 0i64;
    let last = Rc::new(Cell::new(Instant::now()));
    unsafe {
        let (s2, snap, last2) = (s.clone(), snapshot.clone(), last.clone());
        op.add_BytesReceivedChanged(
            &BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(op) = sender
                    && last2.get().elapsed() >= DOWNLOAD_EVENT_INTERVAL
                {
                    last2.set(Instant::now());
                    s2.emit(snap(&op)?);
                }
                Ok(())
            })),
            &mut token,
        )?;
        let s3 = s.clone();
        op.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(op) = sender {
                    s3.emit(snapshot(&op)?);
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

