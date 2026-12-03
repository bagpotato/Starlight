//! Async filter-list updater with conditional requests, limits and integrity checks.
//!
//! The network is abstracted by [`HttpFetcher`] so tests (and the host, if it prefers
//! WinHTTP or another client) can inject their own implementation.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::blocker::Blocker;
use crate::cache::{EngineCache, EngineOrigin, load_or_build};
use crate::lists::{ListMeta, ListSource, ListStore, count_rules, expires_secs, hash_hex};

/// A conditional GET.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    pub url: String,
    pub if_none_match: Option<String>,
    pub if_modified_since: Option<String>,
    /// Implementations should stop reading and return [`FetchError::TooLarge`] past this.
    pub max_bytes: usize,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchResponse {
    /// HTTP 304.
    NotModified,
    /// HTTP 200.
    Ok {
        body: Vec<u8>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
}

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum FetchError {
    #[error("HTTP status {0}")]
    Status(u16),
    #[error("response larger than {0} bytes")]
    TooLarge(usize),
    #[error("timed out")]
    Timeout,
    #[error("network error: {0}")]
    Network(String),
}

/// HTTP client abstraction.
pub trait HttpFetcher: Send + Sync {
    fn fetch(
        &self,
        req: FetchRequest,
    ) -> impl Future<Output = Result<FetchResponse, FetchError>> + Send;
}

/// Why a list update was rejected. The previously stored list is always kept.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum UpdateError {
    #[error("only https:// list URLs are allowed")]
    NotHttps,
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("body is not valid UTF-8")]
    NotUtf8,
    #[error("body looks like HTML or binary, not a filter list")]
    NotAFilterList,
    #[error("list has {got} rules, expected at least {min}")]
    TooFewRules { got: usize, min: usize },
    #[error("list shrank from {old} to {new} rules")]
    Shrunk { old: usize, new: usize },
    #[error("storage error: {0}")]
    Io(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListOutcome {
    Updated {
        rules: usize,
    },
    NotModified,
    /// Not due yet (`! Expires:` / default interval not elapsed).
    Skipped,
    Failed(UpdateError),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateReport {
    pub outcomes: Vec<(String, ListOutcome)>,
}

impl UpdateReport {
    /// Whether any list text changed (the engine needs rebuilding).
    pub fn changed(&self) -> bool {
        self.outcomes
            .iter()
            .any(|(_, o)| matches!(o, ListOutcome::Updated { .. }))
    }

    pub fn outcome(&self, id: &str) -> Option<&ListOutcome> {
        self.outcomes.iter().find(|(i, _)| i == id).map(|(_, o)| o)
    }
}

#[derive(Debug, Clone)]
pub struct UpdaterConfig {
    /// Max list size (default 16 MiB; EasyList is ~1.5 MiB).
    pub max_bytes: usize,
    /// Per-request timeout (default 30 s).
    pub timeout: Duration,
    /// Re-check interval when the list has no `! Expires:` (default 4 days).
    pub default_interval: Duration,
    /// Reject a download with fewer than `old_rules * max_shrink` rules (default 0.5).
    pub max_shrink: f64,
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024,
            timeout: Duration::from_secs(30),
            default_interval: Duration::from_secs(4 * 86_400),
            max_shrink: 0.5,
        }
    }
}

/// Downloads lists into a [`ListStore`] and rebuilds the engine when they change.
///
/// Data folder layout (`data_dir` is provided by the host, e.g.
/// `%LOCALAPPDATA%\Starlight\adblock`): `lists/<id>.list` and `engine.bin`.
pub struct Updater<F> {
    fetcher: F,
    sources: Vec<ListSource>,
    store: ListStore,
    cache: EngineCache,
    data_dir: PathBuf,
    config: UpdaterConfig,
}

impl<F: HttpFetcher> Updater<F> {
    pub fn new(
        fetcher: F,
        data_dir: impl Into<PathBuf>,
        sources: Vec<ListSource>,
    ) -> std::io::Result<Self> {
        let data_dir = data_dir.into();
        Ok(Self {
            fetcher,
            sources,
            store: ListStore::open(data_dir.join("lists"))?,
            cache: EngineCache::new(&data_dir),
            data_dir,
            config: UpdaterConfig::default(),
        })
    }

    pub fn with_config(mut self, config: UpdaterConfig) -> Self {
        self.config = config;
        self
    }

    pub fn fetcher(&self) -> &F {
        &self.fetcher
    }

    pub fn store(&self) -> &ListStore {
        &self.store
    }

    pub fn cache(&self) -> &EngineCache {
        &self.cache
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn sources(&self) -> &[ListSource] {
        &self.sources
    }

    /// Fast startup path (sync): stored lists + fallback, from cache if fresh.
    pub fn load_engine(&self) -> (adblock::Engine, EngineOrigin) {
        load_or_build(&self.cache, &self.store.filter_lists(&self.sources))
    }

    /// Checks every list. With `force = false`, lists that are not due are skipped.
    /// Lists are fetched concurrently; a failure keeps that list's previous version.
    pub async fn update_all(&self, force: bool) -> UpdateReport {
        let now = unix_now();
        let futs = self.sources.iter().map(|s| async move {
            let outcome = if force || self.is_due(s, now) {
                match self.update_one(s, now).await {
                    Ok(o) => o,
                    Err(e) => {
                        tracing::warn!(list = %s.id, error = %e, "adblock list update failed");
                        ListOutcome::Failed(e)
                    }
                }
            } else {
                ListOutcome::Skipped
            };
            (s.id.clone(), outcome)
        });
        UpdateReport {
            outcomes: join_all(futs).await,
        }
    }

    /// Updates lists and, if any changed, rebuilds the engine on a blocking thread,
    /// refreshes the cache and swaps it into `blocker`.
    pub async fn update_and_reload(&self, blocker: &Blocker, force: bool) -> UpdateReport {
        let report = self.update_all(force).await;
        if report.changed() {
            let store = self.store.clone();
            let cache = self.cache.clone();
            let sources = self.sources.clone();
            let built = tokio::task::spawn_blocking(move || {
                load_or_build(&cache, &store.filter_lists(&sources)).0
            })
            .await;
            match built {
                Ok(engine) => blocker.replace_engine(engine),
                Err(e) => tracing::error!(error = %e, "adblock engine rebuild panicked"),
            }
        }
        report
    }

    fn is_due(&self, s: &ListSource, now: u64) -> bool {
        let Some(meta) = self.store.meta(&s.id) else {
            return true;
        };
        if meta.url != s.url {
            return true;
        }
        let interval = meta
            .expires_secs
            .unwrap_or(self.config.default_interval.as_secs());
        now.saturating_sub(meta.checked_at) >= interval
    }

    async fn update_one(&self, s: &ListSource, now: u64) -> Result<ListOutcome, UpdateError> {
        if !s.url.starts_with("https://") {
            return Err(UpdateError::NotHttps);
        }
        let old = self.store.meta(&s.id).filter(|m| m.url == s.url);
        let req = FetchRequest {
            url: s.url.clone(),
            if_none_match: old.as_ref().and_then(|m| m.etag.clone()),
            if_modified_since: old.as_ref().and_then(|m| m.last_modified.clone()),
            max_bytes: self.config.max_bytes,
            timeout: self.config.timeout,
        };
        let resp = match tokio::time::timeout(self.config.timeout, self.fetcher.fetch(req)).await {
            Ok(r) => r?,
            Err(_) => return Err(FetchError::Timeout.into()),
        };
        match resp {
            FetchResponse::NotModified => {
                let Some(mut meta) = old else {
                    // 304 without a stored copy: nothing to keep, treat as failure.
                    return Err(FetchError::Status(304).into());
                };
                meta.checked_at = now;
                self.store
                    .touch(&s.id, &meta)
                    .map_err(|e| UpdateError::Io(e.to_string()))?;
                Ok(ListOutcome::NotModified)
            }
            FetchResponse::Ok {
                body,
                etag,
                last_modified,
            } => {
                if body.len() > self.config.max_bytes {
                    return Err(FetchError::TooLarge(self.config.max_bytes).into());
                }
                let old_rules = old.as_ref().map(|m| m.rules);
                let (text, rules) =
                    validate_list(body, s.min_rules, old_rules, self.config.max_shrink)?;
                let meta = ListMeta {
                    url: s.url.clone(),
                    etag,
                    last_modified,
                    checked_at: now,
                    rules,
                    bytes: text.len(),
                    hash: hash_hex(&text),
                    expires_secs: expires_secs(&text),
                };
                if old.as_ref().is_some_and(|m| m.hash == meta.hash) {
                    self.store
                        .touch(&s.id, &meta)
                        .map_err(|e| UpdateError::Io(e.to_string()))?;
                    return Ok(ListOutcome::NotModified);
                }
                self.store
                    .save(&s.id, &meta, &text)
                    .map_err(|e| UpdateError::Io(e.to_string()))?;
                Ok(ListOutcome::Updated { rules })
            }
        }
    }
}

/// Integrity sanity checks on a downloaded list. Returns the text and its rule count.
///
/// - valid UTF-8 (a BOM is stripped), no NUL bytes;
/// - not an HTML page (captive portals, error pages);
/// - starts with an `[Adblock ...]` header or `!` comment block;
/// - at least `min_rules` rules, and not shrunk below `old_rules * max_shrink`.
pub fn validate_list(
    body: Vec<u8>,
    min_rules: usize,
    old_rules: Option<usize>,
    max_shrink: f64,
) -> Result<(String, usize), UpdateError> {
    let mut text = String::from_utf8(body).map_err(|_| UpdateError::NotUtf8)?;
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    if text.contains('\0') {
        return Err(UpdateError::NotAFilterList);
    }
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let lower = first.to_ascii_lowercase();
    if lower.starts_with("<!doctype") || lower.starts_with("<html") || lower.starts_with('<') {
        return Err(UpdateError::NotAFilterList);
    }
    if !(first.starts_with("[Adblock") || first.starts_with('!')) {
        return Err(UpdateError::NotAFilterList);
    }
    let rules = count_rules(&text);
    if rules < min_rules {
        return Err(UpdateError::TooFewRules {
            got: rules,
            min: min_rules,
        });
    }
    if let Some(old) = old_rules
        && (rules as f64) < (old as f64) * max_shrink
    {
        return Err(UpdateError::Shrunk { old, new: rules });
    }
    Ok((text, rules))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Minimal `join_all` (avoids a `futures` dependency): polls all futures concurrently.
async fn join_all<I>(futs: I) -> Vec<<I::Item as Future>::Output>
where
    I: IntoIterator,
    I::Item: Future,
{
    let mut pinned: Vec<_> = futs.into_iter().map(Box::pin).collect();
    let mut results: Vec<Option<_>> = (0..pinned.len()).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (i, f) in pinned.iter_mut().enumerate() {
            if results[i].is_none() {
                match f.as_mut().poll(cx) {
                    std::task::Poll::Ready(v) => results[i] = Some(v),
                    std::task::Poll::Pending => pending = true,
                }
            }
        }
        if pending {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    })
    .await;
    results
        .into_iter()
        .map(|r| r.expect("all futures completed"))
        .collect()
}
