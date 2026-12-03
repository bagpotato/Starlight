//! Profile-level operations: unpacked browser extensions (`ICoreWebView2Profile7`), clearing
//! browsing data (`ICoreWebView2Profile2::ClearBrowsingData*`) and deleting a profile
//! (`ICoreWebView2Profile8::Delete`).
//!
//! WebView2 only hands out an `ICoreWebView2Profile` through a webview of that profile. If a
//! live tile of the profile exists its webview is used; otherwise a hidden *helper*
//! controller is created for the profile (never attached to the visual tree, never
//! navigated), the queued operations run on it and it is closed once they all completed.

use std::cell::Cell;
use std::rc::Rc;

use sl_ipc::{BrowserExtensionInfo, codes};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler, ClearBrowsingDataCompletedHandler,
    CreateCoreWebView2CompositionControllerCompletedHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler,
};
use windows::Win32::Foundation::E_POINTER;
use windows::core::{HSTRING, Interface};

use super::tile::Live;
use super::util::{get, get_bool, get_string};
use super::{Internal, Shared, Wv2Engine};
use crate::{Completion, EngineError, Result};

/// A WebView2 profile: its name (`None` = the default profile) and InPrivate flag.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProfileKey {
    pub name: Option<String>,
    pub private: bool,
}

/// What to clear (mapped to `COREWEBVIEW2_BROWSING_DATA_KINDS`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClearKinds {
    pub cookies: bool,
    pub cache: bool,
    pub history: bool,
    pub downloads: bool,
    /// Site settings (permissions, zoom...).
    pub settings: bool,
}

impl ClearKinds {
    pub fn bits(self) -> COREWEBVIEW2_BROWSING_DATA_KINDS {
        let mut k = 0;
        if self.cookies {
            // Cookies + every kind of site storage (local storage, IndexedDB, service workers...).
            k |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE.0;
        }
        if self.cache {
            k |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
        }
        if self.history {
            k |= COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0;
        }
        if self.downloads {
            k |= COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY.0;
        }
        if self.settings {
            k |= COREWEBVIEW2_BROWSING_DATA_KINDS_SETTINGS.0;
        }
        COREWEBVIEW2_BROWSING_DATA_KINDS(k)
    }
}

/// One operation on a profile. Every completion is called exactly once, on the UI thread.
pub enum ProfileOp {
    ListExtensions(Completion<Vec<BrowserExtensionInfo>>),
    AddExtension { folder: String, done: Completion<BrowserExtensionInfo> },
    SetExtensionEnabled { id: String, enabled: bool, done: Completion<()> },
    RemoveExtension { id: String, done: Completion<()> },
    /// `range_ms` = `(from, to)` in ms since the epoch; `None` = all time.
    ClearData { kinds: ClearKinds, range_ms: Option<(i64, i64)>, done: Completion<()> },
    /// Marks the profile for deletion: WebView2 closes its webviews and removes its data
    /// folder when the browser process exits (or at the next start).
    Delete { done: Completion<()> },
}

impl ProfileOp {
    fn fail(self, e: EngineError) {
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

/// Hidden controller used only to reach a profile.
pub(crate) struct Helper {
    live: Option<Live>,
    pending: Vec<ProfileOp>,
    busy: Rc<Cell<usize>>,
}

/// Keeps a helper alive while an operation runs; the last one queues `HelperIdle`.
struct BusyGuard {
    busy: Rc<Cell<usize>>,
    shared: Rc<Shared>,
    key: ProfileKey,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        let n = self.busy.get().saturating_sub(1);
        self.busy.set(n);
        if n == 0 {
            self.shared.push(Internal::HelperIdle { key: self.key.clone() });
        }
    }
}

fn guarded<T: 'static>(done: Completion<T>, guard: Option<BusyGuard>) -> Completion<T> {
    Box::new(move |r| {
        done(r);
        drop(guard);
    })
}

fn profile_of(live: &Live) -> Option<ICoreWebView2Profile> {
    let wv13: ICoreWebView2_13 = live.wv.cast().ok()?;
    unsafe { wv13.Profile() }.ok()
}

fn ext_info(e: &ICoreWebView2BrowserExtension) -> windows::core::Result<BrowserExtensionInfo> {
    unsafe {
        Ok(BrowserExtensionInfo {
            id: get_string(|p| e.Id(p))?,
            name: get_string(|p| e.Name(p))?,
            enabled: get_bool(|p| e.IsEnabled(p))?,
            path: None,
        })
    }
}

fn list_items(l: &ICoreWebView2BrowserExtensionList) -> windows::core::Result<Vec<ICoreWebView2BrowserExtension>> {
    let n: u32 = get(|p| unsafe { l.Count(p) })?;
    (0..n.min(1024)).map(|i| unsafe { l.GetValueAtIndex(i) }).collect()
}

fn unsupported(what: &str) -> EngineError {
    EngineError::unsupported(what)
}

type Slot<T> = Rc<Cell<Option<Completion<T>>>>;

/// Splits a completion into one for a WebView2 handler and a slot to fail it with if the
/// call that registers the handler fails synchronously (the handler is then never called).
fn once<T: 'static>(done: Completion<T>) -> (Completion<T>, Slot<T>) {
    let slot: Slot<T> = Rc::new(Cell::new(Some(done)));
    let s = slot.clone();
    (
        Box::new(move |r| {
            if let Some(d) = s.take() {
                d(r);
            }
        }),
        slot,
    )
}

fn fail<T>(slot: &Slot<T>, e: EngineError) {
    if let Some(d) = slot.take() {
        d(Err(e));
    }
}

const NO_EXTENSIONS: &str = "Extensiones (ICoreWebView2Profile7)";

/// Runs `f` with the extension `id` of the profile (`notFound` if it is not loaded).
fn with_extension(
    p7: &ICoreWebView2Profile7,
    id: String,
    done: Completion<()>,
    f: impl FnOnce(ICoreWebView2BrowserExtension, Completion<()>) -> windows::core::Result<()> + 'static,
) {
    let (cb, slot) = once(done);
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
        let found = hr
            .and_then(|_| list.ok_or_else(|| E_POINTER.into()))
            .and_then(|l| list_items(&l))
            .map(|items| items.into_iter().find(|e| ext_info(e).is_ok_and(|i| i.id == id)));
        match found {
            Ok(Some(ext)) => {
                let (cb2, slot2) = once(cb);
                if let Err(e) = f(ext, cb2) {
                    fail(&slot2, e.into());
                }
            }
            Ok(None) => cb(Err(EngineError::new(codes::NOT_FOUND, "esa extensión no está cargada en el perfil"))),
            Err(e) => cb(Err(e.into())),
        }
        Ok(())
    }));
    if let Err(e) = unsafe { p7.GetBrowserExtensions(&handler) } {
        fail(&slot, e.into());
    }
}

fn run(profile: &ICoreWebView2Profile, op: ProfileOp, guard: Option<BusyGuard>) {
    let p7 = || profile.cast::<ICoreWebView2Profile7>().map_err(|_| unsupported(NO_EXTENSIONS));
    match op {
        ProfileOp::ListExtensions(done) => {
            let (cb, slot) = once(guarded(done, guard));
            let p7 = match p7() {
                Ok(p) => p,
                Err(e) => return fail(&slot, e),
            };
            let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
                let r = hr
                    .and_then(|_| list.ok_or_else(|| E_POINTER.into()))
                    .and_then(|l| list_items(&l))
                    .and_then(|items| items.iter().map(ext_info).collect::<windows::core::Result<Vec<_>>>());
                cb(r.map_err(EngineError::from));
                Ok(())
            }));
            if let Err(e) = unsafe { p7.GetBrowserExtensions(&handler) } {
                fail(&slot, e.into());
            }
        }
        ProfileOp::AddExtension { folder, done } => {
            let (cb, slot) = once(guarded(done, guard));
            let p7 = match p7() {
                Ok(p) => p,
                Err(e) => return fail(&slot, e),
            };
            let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext| {
                let r = hr.and_then(|_| ext.ok_or_else(|| E_POINTER.into())).and_then(|e| ext_info(&e));
                cb(r.map_err(|e| {
                    tracing::warn!("AddBrowserExtension: {e}");
                    EngineError::new("invalidExtension", "WebView2 no pudo cargar la extensión (¿manifest no válido?)")
                }));
                Ok(())
            }));
            if let Err(e) = unsafe { p7.AddBrowserExtension(&HSTRING::from(folder.as_str()), &handler) } {
                fail(&slot, e.into());
            }
        }
        ProfileOp::SetExtensionEnabled { id, enabled, done } => {
            let done = guarded(done, guard);
            match p7() {
                Err(e) => done(Err(e)),
                Ok(p7) => with_extension(&p7, id, done, move |ext, done| {
                    let h = BrowserExtensionEnableCompletedHandler::create(Box::new(move |hr| {
                        done(hr.map_err(EngineError::from));
                        Ok(())
                    }));
                    unsafe { ext.Enable(enabled, &h) }
                }),
            }
        }
        ProfileOp::RemoveExtension { id, done } => {
            let done = guarded(done, guard);
            match p7() {
                Err(e) => done(Err(e)),
                Ok(p7) => with_extension(&p7, id, done, move |ext, done| {
                    let h = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |hr| {
                        done(hr.map_err(EngineError::from));
                        Ok(())
                    }));
                    unsafe { ext.Remove(&h) }
                }),
            }
        }
        ProfileOp::ClearData { kinds, range_ms, done } => {
            let (cb, slot) = once(guarded(done, guard));
            let p2 = match profile.cast::<ICoreWebView2Profile2>() {
                Ok(p) => p,
                Err(_) => return fail(&slot, unsupported("Borrar datos de navegación (ICoreWebView2Profile2)")),
            };
            let h = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
                cb(hr.map_err(EngineError::from));
                Ok(())
            }));
            let bits = kinds.bits();
            let r = unsafe {
                match range_ms {
                    // WebView2 takes seconds since the UNIX epoch.
                    Some((from, to)) => p2.ClearBrowsingDataInTimeRange(bits, from as f64 / 1000.0, to as f64 / 1000.0, &h),
                    None => p2.ClearBrowsingData(bits, &h),
                }
            };
            if let Err(e) = r {
                fail(&slot, e.into());
            }
        }
        ProfileOp::Delete { done } => {
            let done = guarded(done, guard);
            match profile.cast::<ICoreWebView2Profile8>() {
                Err(_) => done(Err(unsupported("Borrar perfiles (ICoreWebView2Profile8)"))),
                Ok(p8) => done(unsafe { p8.Delete() }.map_err(EngineError::from)),
            }
        }
    }
}

impl Wv2Engine {
    /// The WebView2 profile key of a sl-core profile id (`badParams` for invalid ids).
    pub fn profile_key(profile_id: Option<&str>, private: bool) -> Result<ProfileKey> {
        let name = crate::policy::profile_name(profile_id).map_err(EngineError::bad_params)?;
        Ok(ProfileKey { name, private })
    }

    /// Runs `op` on a profile: on a live tile of it if there is one, else on a hidden helper
    /// webview created for the purpose.
    pub fn profile_op(&mut self, profile_id: Option<&str>, private: bool, op: ProfileOp) {
        let key = match Self::profile_key(profile_id, private) {
            Ok(k) => k,
            Err(e) => return op.fail(e),
        };
        let deleting = matches!(op, ProfileOp::Delete { .. });
        let from_tile = self
            .tiles
            .values()
            .filter(|t| {
                t.opts.private == key.private
                    && crate::policy::profile_name(t.opts.profile_id.as_deref()).ok().flatten() == key.name
            })
            .find_map(|t| t.live.as_ref().and_then(profile_of));
        if let Some(profile) = from_tile {
            run(&profile, op, None);
            return;
        }
        let shared = self.shared.clone();
        let helper = self.helpers.entry(key.clone()).or_insert_with(|| Helper {
            live: None,
            pending: Vec::new(),
            busy: Rc::new(Cell::new(0)),
        });
        if let Some(profile) = helper.live.as_ref().and_then(profile_of) {
            helper.busy.set(helper.busy.get() + 1);
            let guard = BusyGuard { busy: helper.busy.clone(), shared, key: key.clone() };
            run(&profile, op, Some(guard));
            if deleting {
                // Delete() closes every webview of the profile, the helper included.
                self.helpers.remove(&key);
            }
            return;
        }
        let first = helper.pending.is_empty();
        helper.pending.push(op);
        if first
            && let Err(e) = self.start_helper(&key)
            && let Some(h) = self.helpers.remove(&key)
        {
            for op in h.pending {
                op.fail(e.clone());
            }
        }
    }

    fn start_helper(&self, key: &ProfileKey) -> Result<()> {
        let s = self.shared.clone();
        let k = key.clone();
        let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |hr, cc| {
            s.push(Internal::HelperController { key: k, result: hr.and_then(|_| cc.ok_or(E_POINTER.into())) });
            Ok(())
        }));
        if key.name.is_none() && !key.private {
            // WebView2's unnamed default profile (what default tiles use). A profile *named*
            // "Default" is a different one (`WV2Profile_default`).
            unsafe { self.env3.CreateCoreWebView2CompositionController(self.hwnd, &handler)? };
            tracing::info!("webview auxiliar del perfil predeterminado");
            return Ok(());
        }
        let env10: ICoreWebView2Environment10 =
            self.env.cast().map_err(|_| EngineError::unsupported("perfiles (ICoreWebView2Environment10)"))?;
        unsafe {
            let o = env10.CreateCoreWebView2ControllerOptions()?;
            o.SetProfileName(&HSTRING::from(key.name.clone().unwrap_or_else(|| "Default".into())))?;
            o.SetIsInPrivateModeEnabled(key.private)?;
            env10.CreateCoreWebView2CompositionControllerWithOptions(self.hwnd, &o, &handler)?;
        }
        tracing::info!(profile = ?key.name, private = key.private, "webview auxiliar de perfil");
        Ok(())
    }

    pub(super) fn on_helper_controller(
        &mut self,
        key: ProfileKey,
        result: windows::core::Result<ICoreWebView2CompositionController>,
    ) {
        let Some(helper) = self.helpers.get_mut(&key) else {
            if let Ok(cc) = result
                && let Ok(l) = Live::from_composition(cc)
            {
                l.close();
            }
            return;
        };
        let live = match result.and_then(Live::from_composition) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(profile = ?key.name, "no se pudo crear la webview auxiliar: {e}");
                if let Some(h) = self.helpers.remove(&key) {
                    for op in h.pending {
                        op.fail(EngineError::from(e.clone()));
                    }
                }
                return;
            }
        };
        unsafe {
            let _ = live.ctrl.SetIsVisible(false);
        }
        let Some(profile) = profile_of(&live) else {
            live.close();
            if let Some(h) = self.helpers.remove(&key) {
                for op in h.pending {
                    op.fail(EngineError::unsupported("perfiles (ICoreWebView2_13)"));
                }
            }
            return;
        };
        let ops = std::mem::take(&mut helper.pending);
        let deleting = ops.iter().any(|o| matches!(o, ProfileOp::Delete { .. }));
        let busy = helper.busy.clone();
        helper.live = Some(live);
        for op in ops {
            busy.set(busy.get() + 1);
            run(&profile, op, Some(BusyGuard { busy: busy.clone(), shared: self.shared.clone(), key: key.clone() }));
        }
        if deleting {
            self.helpers.remove(&key);
        }
    }

    /// Every operation on a helper finished: close it (unless more work arrived).
    pub(super) fn on_helper_idle(&mut self, key: ProfileKey) {
        let idle = self.helpers.get(&key).is_some_and(|h| h.busy.get() == 0 && h.pending.is_empty() && h.live.is_some());
        if idle && let Some(h) = self.helpers.remove(&key) {
            if let Some(l) = &h.live {
                l.close();
            }
            tracing::debug!(profile = ?key.name, "webview auxiliar de perfil cerrada");
        }
    }

    pub(super) fn close_helpers(&mut self) {
        for (_, h) in self.helpers.drain() {
            if let Some(l) = &h.live {
                l.close();
            }
            for op in h.pending {
                op.fail(EngineError::new(codes::INTERNAL, "cerrando"));
            }
        }
    }
}
