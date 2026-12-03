use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use sl_adblock::{
    Blocker, EngineCache, EngineOrigin, FetchError, FetchRequest, FetchResponse, FilterList,
    HttpFetcher, ListOutcome, ListSource, RequestType, UpdateError, Updater, UpdaterConfig,
    fingerprint, load_or_build,
};

const PAGE: &str = "https://site.example/";
const URL: &str = "https://lists.example/test.txt";

/// Scripted fetcher: per-URL queue of responses; records every request.
#[derive(Default)]
struct FakeFetcher {
    responses: Mutex<HashMap<String, VecDeque<Result<FetchResponse, FetchError>>>>,
    requests: Mutex<Vec<FetchRequest>>,
    delay: Option<Duration>,
}

impl FakeFetcher {
    fn push(&self, url: &str, r: Result<FetchResponse, FetchError>) {
        self.responses
            .lock()
            .unwrap()
            .entry(url.into())
            .or_default()
            .push_back(r);
    }
    fn last_request(&self) -> FetchRequest {
        self.requests.lock().unwrap().last().cloned().unwrap()
    }
}

impl HttpFetcher for FakeFetcher {
    async fn fetch(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        if let Some(d) = self.delay {
            tokio::time::sleep(d).await;
        }
        let url = req.url.clone();
        self.requests.lock().unwrap().push(req);
        self.responses
            .lock()
            .unwrap()
            .get_mut(&url)
            .and_then(VecDeque::pop_front)
            .unwrap_or(Err(FetchError::Network("no scripted response".into())))
    }
}

fn ok(body: &str, etag: &str) -> Result<FetchResponse, FetchError> {
    Ok(FetchResponse::Ok {
        body: body.as_bytes().to_vec(),
        etag: Some(etag.into()),
        last_modified: Some("Tue, 01 Dec 2026 10:00:00 GMT".into()),
    })
}

const LIST_V1: &str = "[Adblock Plus 2.0]\n! Title: Test\n! Expires: 1 days\n||ads-one.test^\n||ads-two.test^\n||ads-three.test^\n||ads-four.test^\n";
const LIST_V2: &str = "[Adblock Plus 2.0]\n! Title: Test\n||ads-one.test^\n||ads-two.test^\n||ads-three.test^\n||ads-five.test^\n";

struct TempDir(PathBuf);
impl TempDir {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("sl-adblock-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn updater(dir: &TempDir, fetcher: FakeFetcher) -> Updater<FakeFetcher> {
    Updater::new(fetcher, &dir.0, vec![ListSource::new("test", URL, 3)]).unwrap()
}

fn blocks(b: &Blocker, host: &str) -> bool {
    b.check(&format!("https://{host}/x.js"), PAGE, RequestType::Script)
        .block
}

#[tokio::test]
async fn first_run_uses_fallback_then_200_updates_and_reloads() {
    let dir = TempDir::new("200");
    let up = updater(&dir, FakeFetcher::default());
    let (engine, origin) = up.load_engine();
    assert_eq!(origin, EngineOrigin::Compiled);
    let blocker = Blocker::from_engine(engine);
    assert!(
        blocks(&blocker, "doubleclick.net"),
        "fallback works offline"
    );
    assert!(!blocks(&blocker, "ads-one.test"));

    up.fetcher().push(URL, ok(LIST_V1, "\"v1\""));
    let report = up.update_and_reload(&blocker, false).await;
    assert_eq!(
        report.outcome("test"),
        Some(&ListOutcome::Updated { rules: 4 })
    );
    assert!(report.changed());
    assert!(blocks(&blocker, "ads-one.test"));
    assert!(
        blocks(&blocker, "doubleclick.net"),
        "fallback still included"
    );

    let meta = up.store().meta("test").unwrap();
    assert_eq!(meta.etag.as_deref(), Some("\"v1\""));
    assert_eq!(meta.expires_secs, Some(86_400));
    assert_eq!(meta.rules, 4);

    // Next startup comes from the cache.
    let (_, origin) = up.load_engine();
    assert_eq!(origin, EngineOrigin::Cache);
}

#[tokio::test]
async fn not_modified_sends_conditional_headers_and_keeps_list() {
    let dir = TempDir::new("304");
    let up = updater(&dir, FakeFetcher::default());
    up.fetcher().push(URL, ok(LIST_V1, "\"v1\""));
    up.update_all(true).await;

    up.fetcher().push(URL, Ok(FetchResponse::NotModified));
    let report = up.update_all(true).await;
    assert_eq!(report.outcome("test"), Some(&ListOutcome::NotModified));
    assert!(!report.changed());
    let req = up.fetcher().last_request();
    assert_eq!(req.if_none_match.as_deref(), Some("\"v1\""));
    assert_eq!(
        req.if_modified_since.as_deref(),
        Some("Tue, 01 Dec 2026 10:00:00 GMT")
    );
    assert_eq!(up.store().load("test").unwrap().1, LIST_V1);
}

#[tokio::test]
async fn not_due_lists_are_skipped_unless_forced() {
    let dir = TempDir::new("due");
    let up = updater(&dir, FakeFetcher::default());
    up.fetcher().push(URL, ok(LIST_V1, "\"v1\""));
    up.update_all(false).await;
    let report = up.update_all(false).await;
    assert_eq!(report.outcome("test"), Some(&ListOutcome::Skipped));
    assert_eq!(up.fetcher().requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn second_200_replaces_list() {
    let dir = TempDir::new("replace");
    let up = updater(&dir, FakeFetcher::default());
    let blocker = Blocker::with_fallback();
    up.fetcher().push(URL, ok(LIST_V1, "\"v1\""));
    up.fetcher().push(URL, ok(LIST_V2, "\"v2\""));
    up.update_and_reload(&blocker, true).await;
    assert!(blocks(&blocker, "ads-four.test"));
    let r = up.update_and_reload(&blocker, true).await;
    assert_eq!(r.outcome("test"), Some(&ListOutcome::Updated { rules: 4 }));
    assert!(!blocks(&blocker, "ads-four.test"));
    assert!(blocks(&blocker, "ads-five.test"));
    // Same body again (new ETag) is reported as not modified.
    up.fetcher().push(URL, ok(LIST_V2, "\"v3\""));
    let r = up.update_all(true).await;
    assert_eq!(r.outcome("test"), Some(&ListOutcome::NotModified));
}

async fn assert_rejected_keeps_old(
    name: &str,
    resp: Result<FetchResponse, FetchError>,
    expected: UpdateError,
) {
    let dir = TempDir::new(name);
    let up = updater(&dir, FakeFetcher::default()).with_config(UpdaterConfig {
        max_bytes: 4096,
        ..Default::default()
    });
    let blocker = Blocker::with_fallback();
    up.fetcher().push(URL, ok(LIST_V1, "\"v1\""));
    up.update_and_reload(&blocker, true).await;

    up.fetcher().push(URL, resp);
    let report = up.update_and_reload(&blocker, true).await;
    assert_eq!(
        report.outcome("test"),
        Some(&ListOutcome::Failed(expected)),
        "{name}"
    );
    assert!(!report.changed());
    let (meta, text) = up.store().load("test").unwrap();
    assert_eq!(text, LIST_V1, "{name}: old list kept");
    assert_eq!(meta.etag.as_deref(), Some("\"v1\""));
    assert!(blocks(&blocker, "ads-one.test"), "{name}: engine unchanged");
    // A fresh start still loads the old list.
    let (engine, _) = up.load_engine();
    assert!(blocks(&Blocker::from_engine(engine), "ads-four.test"));
}

#[tokio::test]
async fn oversize_is_rejected() {
    let mut big = String::from(LIST_V1);
    while big.len() <= 4096 {
        big.push_str("||filler.test^\n");
    }
    let too_large = UpdateError::Fetch(FetchError::TooLarge(4096));
    assert_rejected_keeps_old("oversize", ok(&big, "\"big\""), too_large.clone()).await;
    assert_rejected_keeps_old(
        "oversize-stream",
        Err(FetchError::TooLarge(4096)),
        too_large,
    )
    .await;
}

#[tokio::test]
async fn bad_content_is_rejected() {
    let html = ok("<!DOCTYPE html><html>captive portal</html>", "x");
    assert_rejected_keeps_old("html", html, UpdateError::NotAFilterList).await;
    let plain = ok("hello world\nfoo\nbar\nbaz\n", "x");
    assert_rejected_keeps_old("nofilter", plain, UpdateError::NotAFilterList).await;
    let binary = Ok(FetchResponse::Ok {
        body: vec![0xff, 0xfe, 0x00, 0x01],
        etag: None,
        last_modified: None,
    });
    assert_rejected_keeps_old("binary", binary, UpdateError::NotUtf8).await;
    let nul = ok("[Adblock Plus 2.0]\n\0\0", "x");
    assert_rejected_keeps_old("nul", nul, UpdateError::NotAFilterList).await;
    let few = ok("[Adblock Plus 2.0]\n||a.test^\n", "x");
    assert_rejected_keeps_old("few", few, UpdateError::TooFewRules { got: 1, min: 3 }).await;
}

#[tokio::test]
async fn shrunk_list_is_rejected() {
    let dir = TempDir::new("shrink");
    let up = updater(&dir, FakeFetcher::default());
    let mut big = String::from("[Adblock Plus 2.0]\n");
    for i in 0..100 {
        big.push_str(&format!("||ads{i}.test^\n"));
    }
    up.fetcher().push(URL, ok(&big, "a"));
    up.fetcher().push(URL, ok(LIST_V1, "b"));
    up.update_all(true).await;
    let r = up.update_all(true).await;
    assert_eq!(
        r.outcome("test"),
        Some(&ListOutcome::Failed(UpdateError::Shrunk {
            old: 100,
            new: 4
        }))
    );
}

#[tokio::test]
async fn failures_keep_old_list() {
    let dns = FetchError::Network("dns".into());
    assert_rejected_keeps_old("network", Err(dns.clone()), UpdateError::Fetch(dns)).await;
    let s = FetchError::Status(503);
    assert_rejected_keeps_old("status", Err(s.clone()), UpdateError::Fetch(s)).await;
}

#[tokio::test]
async fn timeout_is_enforced() {
    let dir = TempDir::new("timeout");
    let fetcher = FakeFetcher {
        delay: Some(Duration::from_secs(30)),
        ..Default::default()
    };
    let up = updater(&dir, fetcher).with_config(UpdaterConfig {
        timeout: Duration::from_millis(50),
        ..Default::default()
    });
    let r = up.update_all(true).await;
    assert_eq!(
        r.outcome("test"),
        Some(&ListOutcome::Failed(UpdateError::Fetch(
            FetchError::Timeout
        )))
    );
    assert!(up.store().load("test").is_none());
}

#[tokio::test]
async fn non_https_and_304_without_copy_fail() {
    let dir = TempDir::new("https");
    let sources = vec![
        ListSource::new("plain", "http://lists.example/a.txt", 1),
        ListSource::new("test", URL, 3),
    ];
    let up = Updater::new(FakeFetcher::default(), &dir.0, sources).unwrap();
    up.fetcher().push(URL, Ok(FetchResponse::NotModified));
    let r = up.update_all(true).await;
    assert_eq!(
        r.outcome("plain"),
        Some(&ListOutcome::Failed(UpdateError::NotHttps))
    );
    assert_eq!(
        r.outcome("test"),
        Some(&ListOutcome::Failed(UpdateError::Fetch(
            FetchError::Status(304)
        )))
    );
    assert_eq!(
        up.fetcher().requests.lock().unwrap().len(),
        1,
        "http URL never fetched"
    );
}

#[test]
fn cache_round_trip_and_invalidation() {
    let dir = TempDir::new("cache");
    let cache = EngineCache::new(&dir.0);
    let lists = vec![
        FilterList::fallback(),
        FilterList::new("x", "||cached.test^\n"),
    ];
    let (_, origin) = load_or_build(&cache, &lists);
    assert_eq!(origin, EngineOrigin::Compiled);
    assert!(cache.path().exists());

    let (engine, origin) = load_or_build(&cache, &lists);
    assert_eq!(origin, EngineOrigin::Cache);
    let b = Blocker::from_engine(engine);
    assert!(blocks(&b, "cached.test"));
    assert!(blocks(&b, "doubleclick.net"));

    // Different lists -> stale cache is discarded.
    let other = vec![FilterList::fallback()];
    assert!(cache.load(fingerprint(&other)).is_none());
    assert!(!cache.path().exists(), "stale cache deleted");

    // Corrupt cache -> rebuilt.
    let _ = load_or_build(&cache, &lists);
    let mut bytes = std::fs::read(cache.path()).unwrap();
    let n = bytes.len();
    bytes[n - 10] ^= 0xff;
    bytes.truncate(n - 3);
    std::fs::write(cache.path(), &bytes).unwrap();
    assert!(cache.load(fingerprint(&lists)).is_none());
    let (_, origin) = load_or_build(&cache, &lists);
    assert_eq!(origin, EngineOrigin::Compiled);

    // Garbage / wrong magic.
    std::fs::write(cache.path(), b"not an engine").unwrap();
    assert!(cache.load(fingerprint(&lists)).is_none());
    cache.clear().unwrap();
    cache.clear().unwrap();
}
