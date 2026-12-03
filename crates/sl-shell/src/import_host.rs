//! Browser import (`import.*`, docs/contract-changes.md): bookmarks and history from Chrome,
//! Edge or Firefox into a Starlight profile, on top of the `sl-import` crate.
//!
//! The UI thread never touches the disk or the store here:
//! * `import.detectBrowsers` scans the profile folders on a short-lived thread.
//! * `import.run` re-detects the source (the UI names it by `(browser, profileId)`, never by
//!   path), then runs [`sl_import::import_profile_with`] over the shared `Mutex<Store>` on a
//!   background thread. The store lock is taken per batch, so the UI's own store calls keep
//!   flowing. Throttled `import.progress` events go to the calling layer only.
//! * `import.cancel` raises the running import's [`AtomicBool`]; it stops at the next batch
//!   and `import.run` fails with `cancelled` (batches already written stay).
//!
//! Replies and events are queued in a `Send` inbox and the window is woken; the bridge
//! drains them in `flush_outbox`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use sl_core::Store;
use sl_ipc::{
    BrowserImportProgress, BrowserImportReport, BrowserImportRunParams, BrowserImportStage, BrowserProfile, Event,
    HostToUi, ImportBrowser, Method, RpcError, RpcResult, UiLayer, codes,
};
use sl_import::{BrowserKind, ImportControl, ImportError, ImportOptions, ImportScope, StoreAccess};

/// Minimum time between two history progress events.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);
/// Error code when an import is already running.
pub const BUSY: &str = "busy";

type Wake = Arc<dyn Fn() + Send + Sync>;
type Detect = Arc<dyn Fn() -> Vec<sl_import::BrowserProfile> + Send + Sync>;
type Inbox = Arc<Mutex<VecDeque<(UiLayer, HostToUi)>>>;

/// Owned by the bridge; cheap to create (no thread until a call arrives).
pub struct ImportHost {
    inbox: Inbox,
    /// Cancel flag of the running import (`None` when idle).
    running: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    detect: Detect,
}

impl Default for ImportHost {
    fn default() -> Self {
        Self::with_detect(Arc::new(sl_import::detect_browsers))
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl ImportHost {
    /// With a custom source-profile scanner (tests).
    pub fn with_detect(detect: Detect) -> Self {
        Self { inbox: Arc::default(), running: Arc::default(), detect }
    }

    /// Replies and events produced by the worker threads since the last call.
    pub fn drain(&self) -> Vec<(UiLayer, HostToUi)> {
        lock(&self.inbox).drain(..).collect()
    }

    #[cfg(test)]
    pub fn is_running(&self) -> bool {
        lock(&self.running).is_some()
    }

    /// Handles one `import.*` call. `Some` = immediate reply; `None` = the reply arrives
    /// later through [`Self::drain`] (after `wake`).
    pub fn dispatch(
        &self,
        layer: UiLayer,
        id: u64,
        m: Method,
        store: Option<Arc<Mutex<Store>>>,
        wake: Wake,
    ) -> Option<Result<Value, RpcError>> {
        match m {
            Method::ImportDetectBrowsers(_) => {
                let (inbox, detect) = (self.inbox.clone(), self.detect.clone());
                let spawned = std::thread::Builder::new().name("sl-import-detect".into()).spawn(move || {
                    let list: Vec<BrowserProfile> = detect().iter().map(to_ipc_profile).collect();
                    let value = serde_json::to_value(list).map_err(|e| RpcError::new(codes::INTERNAL, e.to_string()));
                    push_reply(&inbox, layer, id, value);
                    wake();
                });
                match spawned {
                    Ok(_) => None,
                    Err(e) => Some(Err(RpcError::new(codes::INTERNAL, format!("no se pudo buscar navegadores: {e}")))),
                }
            }
            Method::ImportRun(p) => self.run(layer, id, p, store, wake),
            Method::ImportCancel(_) => Some(Ok(Value::Bool(self.cancel()))),
            other => Some(Err(RpcError::new(codes::UNKNOWN_METHOD, other.name()))),
        }
    }

    /// Raises the running import's cancel flag. Returns whether one was running.
    pub fn cancel(&self) -> bool {
        match lock(&self.running).as_ref() {
            Some(flag) => {
                flag.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    fn run(
        &self,
        layer: UiLayer,
        id: u64,
        p: BrowserImportRunParams,
        store: Option<Arc<Mutex<Store>>>,
        wake: Wake,
    ) -> Option<Result<Value, RpcError>> {
        let Some(store) = store else {
            return Some(Err(RpcError::new(codes::INTERNAL, "la base de datos no está disponible")));
        };
        if !p.bookmarks() && !p.history() {
            return Some(Err(RpcError::new("invalidInput", "elige marcadores, historial o ambos")));
        }
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut running = lock(&self.running);
            if running.is_some() {
                return Some(Err(RpcError::new(BUSY, "ya hay una importación en curso")));
            }
            *running = Some(flag.clone());
        }
        let (inbox, running, detect) = (self.inbox.clone(), self.running.clone(), self.detect.clone());
        let spawned = std::thread::Builder::new().name("sl-import".into()).spawn(move || {
            let emit = |progress: BrowserImportProgress| {
                lock(&inbox).push_back((layer, HostToUi::Event(Event::ImportProgress(progress))));
                wake();
            };
            let sources = detect();
            let result = run_import(&*store, &sources, &p, &flag, &emit);
            *lock(&running) = None;
            let value = result.and_then(|r| serde_json::to_value(r).map_err(|e| RpcError::new(codes::INTERNAL, e.to_string())));
            if let Err(e) = &value {
                tracing::info!(code = %e.code, "importación de navegador terminada con error: {}", e.message);
            }
            push_reply(&inbox, layer, id, value);
            wake();
        });
        match spawned {
            Ok(_) => None,
            Err(e) => {
                *lock(&self.running) = None;
                Some(Err(RpcError::new(codes::INTERNAL, format!("no se pudo iniciar la importación: {e}"))))
            }
        }
    }
}

fn push_reply(inbox: &Inbox, layer: UiLayer, id: u64, value: Result<Value, RpcError>) {
    let r = match value {
        Ok(v) => RpcResult::ok(id, v),
        Err(e) => RpcResult::err(id, e),
    };
    lock(inbox).push_back((layer, HostToUi::Result(r)));
}

fn kind_to_ipc(k: BrowserKind) -> ImportBrowser {
    match k {
        BrowserKind::Chrome => ImportBrowser::Chrome,
        BrowserKind::Edge => ImportBrowser::Edge,
        BrowserKind::Firefox => ImportBrowser::Firefox,
    }
}

fn to_ipc_profile(p: &sl_import::BrowserProfile) -> BrowserProfile {
    BrowserProfile {
        browser: kind_to_ipc(p.browser),
        id: p.id.clone(),
        display_name: p.display_name.clone(),
        path: p.path.to_string_lossy().into_owned(),
        has_bookmarks: p.has_bookmarks,
        has_history: p.has_history,
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn report_to_ipc(r: sl_import::ImportReport) -> BrowserImportReport {
    BrowserImportReport {
        browser: kind_to_ipc(r.browser),
        profile_name: r.profile_name,
        bookmarks_imported: count(r.bookmarks_imported),
        folders_imported: count(r.folders_imported),
        bookmarks_skipped: count(r.bookmarks_skipped),
        history_imported: count(r.history_imported),
        history_skipped: count(r.history_skipped),
        errors: r.errors,
    }
}

/// `ImportError` → IPC error (stable code from `sl-import`, Spanish message for the UI).
pub fn error_to_rpc(e: &ImportError) -> RpcError {
    let message = match e {
        ImportError::PrivateProfile(_) => "no se puede importar en un perfil privado".to_owned(),
        ImportError::NotFound(_) => "no existe ese perfil de Starlight".to_owned(),
        ImportError::InvalidProfile(_) => "la carpeta del perfil del navegador ya no existe".to_owned(),
        ImportError::Cancelled => "importación cancelada".to_owned(),
        other => format!("no se pudo importar: {other}"),
    };
    RpcError::new(e.code(), message)
}

fn stage_to_ipc(s: sl_import::ImportStage) -> BrowserImportStage {
    match s {
        sl_import::ImportStage::Bookmarks => BrowserImportStage::Bookmarks,
        sl_import::ImportStage::History => BrowserImportStage::History,
        sl_import::ImportStage::Done => BrowserImportStage::Done,
    }
}

/// The whole `import.run` on the calling thread (unit-tested): resolve the source among
/// `sources`, import into the target, report progress (stage changes and the end always,
/// history batches at most every [`PROGRESS_INTERVAL`]).
pub fn run_import(
    access: &dyn StoreAccess,
    sources: &[sl_import::BrowserProfile],
    p: &BrowserImportRunParams,
    cancel: &AtomicBool,
    emit: &(dyn Fn(BrowserImportProgress) + Sync),
) -> Result<BrowserImportReport, RpcError> {
    let target = sl_ipc::store::profile_or_default(&p.target_profile_id);
    let source = sources
        .iter()
        .find(|s| kind_to_ipc(s.browser) == p.browser && s.id == p.profile_id)
        .ok_or_else(|| RpcError::new(codes::NOT_FOUND, "no se encontró ese perfil del navegador"))?;
    let options = ImportOptions {
        scope: ImportScope { bookmarks: p.bookmarks(), history: p.history() },
        max_history_rows: p.history_rows() as usize,
        target_folder_name: p.folder_name(),
        ..ImportOptions::default()
    };
    let last: Mutex<Option<(sl_import::ImportStage, Instant)>> = Mutex::new(None);
    let progress = |pr: &sl_import::ImportProgress| {
        let now = Instant::now();
        {
            let mut last = lock(&last);
            let throttled = matches!(*last, Some((stage, at)) if stage == pr.stage && now.duration_since(at) < PROGRESS_INTERVAL)
                && pr.total.is_none_or(|t| pr.done < t);
            if throttled {
                return;
            }
            *last = Some((pr.stage, now));
        }
        emit(BrowserImportProgress { stage: stage_to_ipc(pr.stage), done: count(pr.done), total: pr.total.map(count) });
    };
    let ctl = ImportControl { cancel: Some(cancel), progress: Some(&progress) };
    sl_import::import_profile_with(access, target, source, &options, &ctl)
        .map(report_to_ipc)
        .map_err(|e| error_to_rpc(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    use serde_json::json;
    use sl_core::DEFAULT_PROFILE_ID;
    use sl_ipc::BrowserImportScope;

    /// A unique scratch folder under the system temp dir (removed on drop).
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            static N: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "sl-import-host-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("scratch dir");
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A Chrome `Default` profile with two bookmarks (one unsafe) and no history file.
    fn chrome_profile(root: &std::path::Path) -> sl_import::BrowserProfile {
        let dir = root.join("Google").join("Chrome").join("User Data").join("Default");
        std::fs::create_dir_all(&dir).unwrap();
        let bookmarks = json!({
            "roots": {
                "bookmark_bar": {
                    "type": "folder", "name": "Barra de marcadores",
                    "children": [
                        {"type": "url", "name": "Ejemplo", "url": "https://example.com/"},
                        {"type": "url", "name": "Malo", "url": "javascript:alert(1)"}
                    ]
                },
                "other": {"type": "folder", "name": "Otros", "children": []}
            }
        });
        std::fs::write(dir.join("Bookmarks"), bookmarks.to_string()).unwrap();
        let found = sl_import::detect_browsers_in(Some(root), None);
        found.into_iter().find(|p| p.id == "chrome:Default").expect("detected Default profile")
    }

    fn params(scope: Option<BrowserImportScope>) -> BrowserImportRunParams {
        BrowserImportRunParams {
            target_profile_id: None,
            browser: ImportBrowser::Chrome,
            profile_id: "chrome:Default".into(),
            scope,
            max_history_rows: None,
            target_folder_name: Some("Importado de Chrome".into()),
        }
    }

    fn shared_store() -> Arc<Mutex<Store>> {
        Arc::new(Mutex::new(Store::open_in_memory().unwrap()))
    }

    #[test]
    fn imports_bookmarks_and_reports_progress() {
        let tmp = Scratch::new("ok");
        let src = chrome_profile(&tmp.0);
        let store = shared_store();
        let events = Mutex::new(Vec::new());
        let emit = |p: BrowserImportProgress| lock(&events).push(p);
        let cancel = AtomicBool::new(false);
        let report = run_import(&*store, &[src], &params(None), &cancel, &emit).expect("import");
        assert_eq!(report.browser, ImportBrowser::Chrome);
        assert_eq!(report.bookmarks_imported, 1);
        assert_eq!(report.bookmarks_skipped, 1, "javascript: is never imported");
        assert!(report.folders_imported >= 1, "wrapper folder");
        assert!(!report.errors.is_empty(), "missing History is a non-fatal error");
        let events = lock(&events);
        assert_eq!(events.first().map(|e| e.stage), Some(BrowserImportStage::Bookmarks));
        assert_eq!(events.last().map(|e| e.stage), Some(BrowserImportStage::Done));
        let tree = lock(&store).bookmarks().tree(DEFAULT_PROFILE_ID).unwrap();
        let text = serde_json::to_string(&tree).unwrap();
        assert!(text.contains("Importado de Chrome") && text.contains("https://example.com/"), "{text}");
        assert!(!text.contains("javascript:"));
    }

    #[test]
    fn refuses_private_profiles_and_unknown_sources() {
        let tmp = Scratch::new("private");
        let src = chrome_profile(&tmp.0);
        let store = shared_store();
        let private = lock(&store).profiles().create("Privado", true).unwrap();
        let cancel = AtomicBool::new(false);
        let mut p = params(None);
        p.target_profile_id = Some(private.id);
        let err = run_import(&*store, std::slice::from_ref(&src), &p, &cancel, &|_| {}).unwrap_err();
        assert_eq!(err.code, "privateProfile");

        let mut p = params(None);
        p.profile_id = "chrome:Profile 9".into();
        let err = run_import(&*store, std::slice::from_ref(&src), &p, &cancel, &|_| {}).unwrap_err();
        assert_eq!(err.code, codes::NOT_FOUND, "the UI names a detected profile, never a path");

        let mut p = params(None);
        p.browser = ImportBrowser::Edge;
        assert_eq!(run_import(&*store, &[src], &p, &cancel, &|_| {}).unwrap_err().code, codes::NOT_FOUND);
    }

    #[test]
    fn cancelled_before_start() {
        let tmp = Scratch::new("cancel");
        let src = chrome_profile(&tmp.0);
        let store = shared_store();
        let cancel = AtomicBool::new(true);
        let err = run_import(&*store, &[src], &params(None), &cancel, &|_| {}).unwrap_err();
        assert_eq!(err.code, "cancelled");
        assert_eq!(err.message, "importación cancelada");
    }

    fn wait_for_reply(host: &ImportHost, want: u64) -> (Vec<HostToUi>, RpcResult) {
        let start = Instant::now();
        let mut seen = Vec::new();
        loop {
            for (layer, msg) in host.drain() {
                assert_eq!(layer, UiLayer::Overlay, "everything goes back to the calling layer");
                match msg {
                    HostToUi::Result(r) if r.id() == want => return (seen, r),
                    other => seen.push(other),
                }
            }
            assert!(start.elapsed() < Duration::from_secs(20), "no reply");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn host_runs_in_background_and_replies_through_the_inbox() {
        let tmp = Scratch::new("host");
        let root = tmp.0.clone();
        chrome_profile(&root);
        let host = ImportHost::with_detect(Arc::new(move || sl_import::detect_browsers_in(Some(&root), None)));
        let wakes = Arc::new(AtomicUsize::new(0));
        let w = wakes.clone();
        let wake: Wake = Arc::new(move || {
            w.fetch_add(1, Ordering::Relaxed);
        });
        let store = shared_store();

        // detectBrowsers
        let r = host.dispatch(UiLayer::Overlay, 1, Method::ImportDetectBrowsers(sl_ipc::EmptyParams {}), None, wake.clone());
        assert!(r.is_none(), "answered later");
        let (_, res) = wait_for_reply(&host, 1);
        let RpcResult::Ok { value, .. } = res else { panic!("{res:?}") };
        let list: Vec<BrowserProfile> = serde_json::from_value(value).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].browser, list[0].id.as_str(), list[0].has_bookmarks), (ImportBrowser::Chrome, "chrome:Default", true));

        // run
        let m = Method::ImportRun(params(Some(BrowserImportScope { bookmarks: Some(true), history: Some(false) })));
        assert!(host.dispatch(UiLayer::Overlay, 2, m, Some(store.clone()), wake.clone()).is_none());
        let (events, res) = wait_for_reply(&host, 2);
        let RpcResult::Ok { value, .. } = res else { panic!("{res:?}") };
        let report: BrowserImportReport = serde_json::from_value(value).unwrap();
        assert_eq!(report.bookmarks_imported, 1);
        assert!(report.errors.is_empty(), "history not requested: {:?}", report.errors);
        assert!(events.iter().any(|e| matches!(e, HostToUi::Event(Event::ImportProgress(p)) if p.stage == BrowserImportStage::Done)));
        assert!(wakes.load(Ordering::Relaxed) >= 2);
        assert!(!host.is_running());
        assert!(!host.cancel(), "nothing to cancel when idle");
        let r = host.dispatch(UiLayer::Overlay, 3, Method::ImportCancel(sl_ipc::EmptyParams {}), None, wake.clone());
        assert_eq!(r.unwrap().unwrap(), Value::Bool(false));
    }

    #[test]
    fn host_rejects_busy_empty_scope_and_missing_store() {
        let host = ImportHost::with_detect(Arc::new(Vec::new));
        let wake: Wake = Arc::new(|| {});
        let run = |scope| Method::ImportRun(params(scope));
        let none = host.dispatch(UiLayer::Overlay, 1, run(None), None, wake.clone()).unwrap().unwrap_err();
        assert_eq!(none.code, codes::INTERNAL);
        let empty = BrowserImportScope { bookmarks: Some(false), history: Some(false) };
        let err = host.dispatch(UiLayer::Overlay, 2, run(Some(empty)), Some(shared_store()), wake.clone()).unwrap().unwrap_err();
        assert_eq!(err.code, "invalidInput");

        // Simulate a running import: a second one is refused and cancel raises its flag.
        let flag = Arc::new(AtomicBool::new(false));
        *lock(&host.running) = Some(flag.clone());
        let err = host.dispatch(UiLayer::Overlay, 3, run(None), Some(shared_store()), wake.clone()).unwrap().unwrap_err();
        assert_eq!(err.code, BUSY);
        assert!(host.cancel());
        assert!(flag.load(Ordering::Relaxed));
    }
}
