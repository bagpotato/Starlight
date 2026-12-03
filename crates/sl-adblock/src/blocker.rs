//! The thread-safe blocker used by the engine.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use serde::Serialize;

use crate::host::{Allowlist, normalize_host};
use crate::lists::{FilterList, build_engine};
use crate::resource_type::RequestType;
use crate::stats::Stats;

/// Verdict for one network request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    /// Cancel the request (WebView2: set a 403/empty response, or the redirect below).
    pub block: bool,
    /// When blocking, a replacement resource to serve instead (adblock-rust format,
    /// a `data:<mime>;base64,...` URL). Only set if redirect resources were loaded.
    pub redirect: Option<String>,
    /// An `$important` rule matched (exceptions were ignored).
    pub important: bool,
    /// `$removeparam` produced a cleaned URL; use it if the request is not blocked.
    pub rewritten_url: Option<String>,
}

impl Decision {
    pub const ALLOW: Decision = Decision {
        block: false,
        redirect: None,
        important: false,
        rewritten_url: None,
    };
}

/// Cosmetic resources of a page, for injection at document start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CosmeticResources {
    /// Selectors to hide (`display: none !important`), sorted.
    pub hide_selectors: Vec<String>,
    /// JSON-encoded procedural / action filters (adblock-rust format).
    pub procedural_actions: Vec<String>,
    /// Class/id selectors excepted from generic rules; pass to
    /// [`Blocker::generic_hidden_selectors`].
    pub exceptions: HashSet<String>,
    /// Scriptlet code to inject (empty unless scriptlet resources were loaded).
    pub injected_script: String,
    /// `$generichide`: don't query generic class/id rules for this page.
    pub generichide: bool,
}

/// Ad/tracker blocker. `Send + Sync`; share it as `Arc<Blocker>`.
pub struct Blocker {
    engine: RwLock<Arc<adblock::Engine>>,
    enabled: AtomicBool,
    allowlist: RwLock<Allowlist>,
    stats: Stats,
}

impl std::fmt::Debug for Blocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Blocker")
            .field("enabled", &self.is_enabled())
            .field("allowlist", &self.allowed_sites())
            .finish_non_exhaustive()
    }
}

impl Blocker {
    /// Compiles `lists` into a new blocker (enabled, empty allowlist).
    pub fn new(lists: &[FilterList]) -> Self {
        Self::from_engine(build_engine(lists))
    }

    /// Blocker with only the built-in fallback list.
    pub fn with_fallback() -> Self {
        Self::new(&[FilterList::fallback()])
    }

    pub fn from_engine(engine: adblock::Engine) -> Self {
        Self {
            engine: RwLock::new(Arc::new(engine)),
            enabled: AtomicBool::new(true),
            allowlist: RwLock::new(Allowlist::default()),
            stats: Stats::default(),
        }
    }

    /// Swaps the engine (after a list update). In-flight checks finish on the old one.
    pub fn replace_engine(&self, engine: adblock::Engine) {
        *self.engine.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(engine);
    }

    fn engine(&self) -> Arc<adblock::Engine> {
        Arc::clone(&self.engine.read().unwrap_or_else(|e| e.into_inner()))
    }

    // ---- global switch -------------------------------------------------------------

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    // ---- per-site exceptions -------------------------------------------------------

    /// Disables blocking on a site (and its subdomains). Returns the normalized host.
    pub fn allow_site(&self, host_or_url: &str) -> Option<String> {
        self.allowlist
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(host_or_url)
    }

    /// Re-enables blocking on a site. Returns whether it was allowlisted.
    pub fn disallow_site(&self, host_or_url: &str) -> bool {
        self.allowlist
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(host_or_url)
    }

    /// Replaces the whole allowlist (e.g. loaded from settings).
    pub fn set_allowed_sites<I, S>(&self, sites: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut list = Allowlist::default();
        for s in sites {
            list.insert(s.as_ref());
        }
        *self.allowlist.write().unwrap_or_else(|e| e.into_inner()) = list;
    }

    pub fn allowed_sites(&self) -> Vec<String> {
        self.allowlist
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .hosts()
    }

    /// Whether the page `host_or_url` is allowlisted.
    pub fn is_site_allowed(&self, host_or_url: &str) -> bool {
        self.allowlist
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(host_or_url)
    }

    /// Whether blocking applies to a page (enabled and not allowlisted).
    pub fn is_active_for(&self, page_url: &str) -> bool {
        self.is_enabled() && !self.is_site_allowed(page_url)
    }

    // ---- network -------------------------------------------------------------------

    /// Checks a request for `url` made by the page at `source_url` (the tile's top-level
    /// URL; for top-level navigations pass the request URL itself or an empty string).
    pub fn check(&self, url: &str, source_url: &str, ty: RequestType) -> Decision {
        if !self.is_enabled() || !is_blockable_scheme(url) {
            return Decision::ALLOW;
        }
        // A top-level navigation is judged by its destination: the page that started it
        // must not lend its allowlist exception to the document it navigates to.
        let page = if source_url.is_empty() || ty == RequestType::Document {
            url
        } else {
            source_url
        };
        {
            let allow = self.allowlist.read().unwrap_or_else(|e| e.into_inner());
            if !allow.is_empty()
                && normalize_host(page).is_some_and(|h| allow.contains_normalized(&h))
            {
                return Decision::ALLOW;
            }
        }
        let Ok(request) = adblock::request::Request::new(url, page, ty.as_adblock_str(), "get")
        else {
            return Decision::ALLOW;
        };
        let engine = self.engine.read().unwrap_or_else(|e| e.into_inner());
        let r = engine.check_network_request(&request);
        let block = r.should_block();
        Decision {
            block,
            redirect: if block { r.redirect } else { None },
            important: r.important,
            rewritten_url: if block { None } else { r.rewritten_url },
        }
    }

    /// Like [`Blocker::check`], and counts the request for `tile` when blocked.
    pub fn check_for_tile(
        &self,
        tile: &str,
        url: &str,
        source_url: &str,
        ty: RequestType,
    ) -> Decision {
        let d = self.check(url, source_url, ty);
        if d.block {
            self.stats.record(tile);
        }
        d
    }

    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    // ---- cosmetic ------------------------------------------------------------------

    /// Cosmetic resources for a page, or `None` when blocking is off for it.
    pub fn cosmetic_resources(&self, page_url: &str) -> Option<CosmeticResources> {
        if !self.is_active_for(page_url) || !is_blockable_scheme(page_url) {
            return None;
        }
        let r = self.engine().url_cosmetic_resources(page_url);
        let mut hide_selectors: Vec<String> = r.hide_selectors.into_iter().collect();
        hide_selectors.sort_unstable();
        let mut procedural_actions: Vec<String> = r.procedural_actions.into_iter().collect();
        procedural_actions.sort_unstable();
        Some(CosmeticResources {
            hide_selectors,
            procedural_actions,
            exceptions: r.exceptions,
            injected_script: r.injected_script,
            generichide: r.generichide,
        })
    }

    /// Site-specific selectors to hide on `page_url` (sorted; empty when inactive).
    pub fn hidden_selectors(&self, page_url: &str) -> Vec<String> {
        self.cosmetic_resources(page_url)
            .map(|r| r.hide_selectors)
            .unwrap_or_default()
    }

    /// Generic selectors triggered by classes/ids seen in the page (from a
    /// MutationObserver in the injected script).
    pub fn generic_hidden_selectors(
        &self,
        page_url: &str,
        classes: &[String],
        ids: &[String],
        exceptions: &HashSet<String>,
    ) -> Vec<String> {
        if !self.is_active_for(page_url) {
            return Vec::new();
        }
        self.engine()
            .hidden_class_id_selectors(classes, ids, exceptions)
    }

    /// A CSS stylesheet hiding [`Blocker::hidden_selectors`], or `None` if there is nothing
    /// to hide. Selectors are grouped in chunks so one invalid selector only drops its chunk.
    pub fn style_sheet_for(&self, page_url: &str) -> Option<String> {
        let selectors = self.hidden_selectors(page_url);
        style_sheet(&selectors)
    }
}

/// Builds `sel,sel{display:none!important}` rules, 256 selectors per rule.
///
/// Defense in depth: adblock-rust is built without `css-validation` (it would pull new
/// crates), so selectors from remote lists are not parsed by it. Any selector that could
/// leave its rule or the `<style>` element (see [`is_safe_cosmetic_selector`]) is dropped.
pub fn style_sheet(selectors: &[String]) -> Option<String> {
    let safe: Vec<&str> = selectors
        .iter()
        .map(String::as_str)
        .filter(|s| is_safe_cosmetic_selector(s))
        .collect();
    if safe.is_empty() {
        return None;
    }
    let mut css = String::new();
    for chunk in safe.chunks(256) {
        css.push_str(&chunk.join(","));
        css.push_str("{display:none!important}\n");
    }
    Some(css)
}

/// Longest selector accepted into a cosmetic style sheet.
const MAX_SELECTOR_LEN: usize = 4096;

/// Whether a hide selector can be pasted into `sel{...}` without escaping its rule.
///
/// Rejects empty/oversized selectors, control characters (`\0`, `\r`, `\n`, `\f`, ...),
/// comments (`/*`, `*/`) and `</` anywhere. Outside quoted strings it rejects
/// block/declaration delimiters (`{`, `}`, `;`), at-rules (`@`), `url(` (case-insensitive)
/// and unbalanced parentheses/brackets; quoted strings must also be balanced. Backslash
/// escapes are handled cleanly both inside and outside quoted strings.
pub fn is_safe_cosmetic_selector(sel: &str) -> bool {
    let t = sel.trim();
    if t.is_empty() || t.len() > MAX_SELECTOR_LEN {
        return false;
    }
    if t.contains("</") || t.contains("/*") || t.contains("*/") {
        return false;
    }
    let mut quote: Option<char> = None;
    let mut stack: Vec<char> = Vec::new();
    let mut chars = t.char_indices();
    while let Some((idx, c)) = chars.next() {
        if c.is_control() {
            return false;
        }
        match (quote, c) {
            (_, '\\') => match chars.next() {
                Some((_, n)) if !n.is_control() => {}
                _ => return false,
            },
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{' | '}' | ';' | '@') => return false,
            (None, 'u' | 'U')
                if t[idx..]
                    .get(..4)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url(")) =>
            {
                return false;
            }
            (None, '(' | '[') => stack.push(c),
            (None, ')') => {
                if stack.pop() != Some('(') {
                    return false;
                }
            }
            (None, ']') => {
                if stack.pop() != Some('[') {
                    return false;
                }
            }
            (None, _) => {}
        }
    }
    quote.is_none() && stack.is_empty()
}

fn is_blockable_scheme(url: &str) -> bool {
    let b = url.as_bytes();
    let starts = |p: &str| b.len() >= p.len() && b[..p.len()].eq_ignore_ascii_case(p.as_bytes());
    starts("https://") || starts("http://") || starts("wss://") || starts("ws://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocker_is_send_sync() {
        fn assert<T: Send + Sync>() {}
        assert::<Blocker>();
    }

    #[test]
    fn schemes() {
        assert!(is_blockable_scheme("HTTPS://x"));
        assert!(is_blockable_scheme("wss://x"));
        assert!(!is_blockable_scheme("data:text/plain,x"));
        assert!(!is_blockable_scheme("starlight://app/base.html"));
        assert!(!is_blockable_scheme("blob:https://x/1"));
    }

    #[test]
    fn stylesheet_chunks() {
        assert_eq!(style_sheet(&[]), None);
        let s: Vec<String> = (0..300).map(|i| format!(".a{i}")).collect();
        let css = style_sheet(&s).unwrap();
        assert_eq!(css.matches("{display:none!important}").count(), 2);
    }

    #[test]
    fn stylesheet_drops_injection_selectors() {
        let evil = [
            "a}body{background:url(https://evil.example/x)}b",
            "@import url(https://evil.example/x.css)",
            "a;b",
            "a{",
            "</style><script>alert(1)</script>",
            "a\u{0}b",
            "a\rb",
            "a\nb",
            "a\u{c}b",
            "a /* comment",
            "*/ b",
            "",
            "   ",
            "a[title=\"x]{}",
            "a\\",
            "div:not(.ad",
            "div.ad)",
            "div[data-x",
            "div]",
            "div[a=(]",
            "a[x=url(https://evil.example/x)]",
            "a[x=URL(https://evil.example/x)]",
        ];
        let mut sels: Vec<String> = evil.iter().map(|s| s.to_string()).collect();
        assert_eq!(style_sheet(&sels), None);
        sels.push(".ad-banner".into());
        sels.push("div[id^=\"ad-\"] > a".into());
        sels.push("div[style=\"width:300px;height:250px;\"]".into());
        sels.push("div:not(.keep, [data-ok=\"(1)\"])".into());
        sels.push("div[title=\"\\\"quoted\\\"\"]".into());
        let css = style_sheet(&sels).unwrap();
        assert_eq!(
            css,
            ".ad-banner,div[id^=\"ad-\"] > a,div[style=\"width:300px;height:250px;\"],\
             div:not(.keep, [data-ok=\"(1)\"]),div[title=\"\\\"quoted\\\"\"]\
             {display:none!important}\n"
        );
    }

    #[test]
    fn document_navigation_ignores_source_allowlist() {
        let b = Blocker::new(&[FilterList::new("t", "||ads.example^")]);
        b.allow_site("allowed.example");
        // A subresource of the allowed page is not blocked...
        assert!(
            !b.check(
                "https://ads.example/x.js",
                "https://allowed.example/",
                RequestType::Script
            )
            .block
        );
        // ...but navigating the tile to a blocked document still is.
        assert!(
            b.check(
                "https://ads.example/",
                "https://allowed.example/",
                RequestType::Document
            )
            .block
        );
    }
}
