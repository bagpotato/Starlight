//! # sl-adblock
//!
//! Starlight's native ad/tracker blocker: a small wrapper over Brave's
//! [`adblock`](https://crates.io/crates/adblock) crate (adblock-rust, MPL-2.0).
//!
//! - [`Blocker`]: thread-safe network checks ([`Blocker::check`]), cosmetic filters,
//!   per-site allowlist, global switch and blocked-request [`Stats`].
//! - [`request_type_for`]: pure mapping from WebView2 resource contexts.
//! - [`Updater`]: async EasyList/EasyPrivacy updater over an injectable [`HttpFetcher`],
//!   with ETag/Last-Modified, size limit, timeout, integrity checks and atomic replacement.
//! - [`EngineCache`]: serialized engine for fast startup, invalidated by version and lists.
//!
//! See `README.md` for the integration with `sl-engine`.

mod blocker;
mod cache;
mod host;
#[cfg(feature = "http")]
pub mod http;
mod lists;
mod resource_type;
mod stats;
mod updater;

pub use blocker::{Blocker, CosmeticResources, Decision, style_sheet};
pub use cache::{ADBLOCK_VERSION, CACHE_FORMAT_VERSION, EngineCache, EngineOrigin, load_or_build};
pub use host::{Allowlist, normalize_host};
pub use lists::{
    FALLBACK_ID, FALLBACK_LIST, FilterList, ListMeta, ListSource, ListStore, build_engine,
    count_rules, fingerprint,
};
pub use resource_type::{RequestType, WebResourceContext, request_type_for, request_type_from_raw};
pub use stats::Stats;
pub use updater::{
    FetchError, FetchRequest, FetchResponse, HttpFetcher, ListOutcome, UpdateError, UpdateReport,
    Updater, UpdaterConfig, validate_list,
};

/// Re-export of the underlying engine type (for `Blocker::from_engine` / `replace_engine`).
pub use adblock::Engine;
