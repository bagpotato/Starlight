use std::collections::HashSet;
use std::time::{Duration, Instant};

use sl_adblock::{Blocker, FilterList, RequestType, build_engine};

const PAGE: &str = "https://news.example.com/article";

#[test]
fn fallback_blocks_known_ad_urls() {
    let b = Blocker::with_fallback();
    let blocked = [
        (
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            RequestType::Script,
        ),
        (
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            RequestType::Script,
        ),
        (
            "https://www.google-analytics.com/analytics.js",
            RequestType::Script,
        ),
        ("https://ib.adnxs.com/ut/v3", RequestType::Xhr),
        (
            "https://cdn.taboola.com/libtrc/x/loader.js",
            RequestType::Script,
        ),
        (
            "https://www.facebook.com/tr?id=1&ev=PageView",
            RequestType::Image,
        ),
        (
            "https://static.example.org/adsbygoogle.js",
            RequestType::Script,
        ),
        ("wss://ws.criteo.com/socket", RequestType::Websocket),
    ];
    for (url, ty) in blocked {
        assert!(b.check(url, PAGE, ty).block, "should block {url}");
    }
    let allowed = [
        ("https://news.example.com/app.js", RequestType::Script),
        (
            "https://cdn.jsdelivr.net/npm/react@18.3.1/umd/react.production.min.js",
            RequestType::Script,
        ),
        ("https://www.google.com/search?q=x", RequestType::Document),
        ("data:image/png;base64,AAAA", RequestType::Image),
        ("starlight://app/base.html", RequestType::Document),
    ];
    for (url, ty) in allowed {
        assert!(!b.check(url, PAGE, ty).block, "should allow {url}");
    }
}

#[test]
fn third_party_option_is_respected() {
    let b = Blocker::with_fallback();
    let url = "https://www.google-analytics.com/analytics.js";
    assert!(b.check(url, PAGE, RequestType::Script).block);
    assert!(
        !b.check(
            url,
            "https://analytics.google-analytics.com/",
            RequestType::Script
        )
        .block
    );
}

#[test]
fn per_site_exceptions() {
    let b = Blocker::with_fallback();
    let ad = "https://securepubads.g.doubleclick.net/tag/js/gpt.js";
    assert_eq!(
        b.allow_site("https://WWW.Example.com/").as_deref(),
        Some("example.com")
    );
    assert!(b.is_site_allowed("news.example.com"));
    assert!(
        !b.check(ad, PAGE, RequestType::Script).block,
        "subdomain of allowlisted site"
    );
    assert!(b.check(ad, "https://other.org/", RequestType::Script).block);
    assert!(b.hidden_selectors("https://example.com/").is_empty());

    assert!(b.disallow_site("example.com"));
    assert!(b.check(ad, PAGE, RequestType::Script).block);

    b.set_allowed_sites(["a.com", "www.b.com", "not a host://"]);
    assert_eq!(
        b.allowed_sites(),
        vec!["a.com".to_string(), "b.com".to_string()]
    );
}

#[test]
fn exception_rules_in_lists() {
    let b = Blocker::new(&[FilterList::new(
        "t",
        "||ads.test^\n@@||ads.test/allowed/*\n||evil.test^$important\n@@||evil.test^\n",
    )]);
    assert!(
        b.check("https://ads.test/banner.js", PAGE, RequestType::Script)
            .block
    );
    assert!(
        !b.check("https://ads.test/allowed/x.js", PAGE, RequestType::Script)
            .block
    );
    let d = b.check("https://evil.test/x.js", PAGE, RequestType::Script);
    assert!(d.block && d.important);
}

#[test]
fn disabled_mode_allows_everything() {
    let b = Blocker::with_fallback();
    let ad = "https://securepubads.g.doubleclick.net/tag/js/gpt.js";
    b.set_enabled(false);
    assert!(!b.is_enabled());
    assert!(!b.check(ad, PAGE, RequestType::Script).block);
    assert!(b.cosmetic_resources(PAGE).is_none());
    assert!(b.style_sheet_for(PAGE).is_none());
    b.set_enabled(true);
    assert!(b.check(ad, PAGE, RequestType::Script).block);
}

#[test]
fn resource_types_matter() {
    let b = Blocker::new(&[FilterList::new(
        "t",
        "||img.test^$image\n||frames.test^$subdocument\n",
    )]);
    assert!(
        b.check("https://img.test/a.png", PAGE, RequestType::Image)
            .block
    );
    assert!(
        !b.check("https://img.test/a.js", PAGE, RequestType::Script)
            .block
    );
    assert!(
        b.check("https://frames.test/f.html", PAGE, RequestType::Subdocument)
            .block
    );
    assert!(
        !b.check("https://frames.test/f.html", PAGE, RequestType::Document)
            .block
    );
}

#[test]
fn stats_per_tile_and_session() {
    let b = Blocker::with_fallback();
    let ad = "https://ib.adnxs.com/ut/v3";
    b.check_for_tile("t1", ad, PAGE, RequestType::Xhr);
    b.check_for_tile("t1", ad, PAGE, RequestType::Xhr);
    b.check_for_tile("t2", ad, PAGE, RequestType::Xhr);
    b.check_for_tile(
        "t2",
        "https://news.example.com/ok.js",
        PAGE,
        RequestType::Script,
    );
    assert_eq!(b.stats().tile_count("t1"), 2);
    assert_eq!(b.stats().tile_count("t2"), 1);
    assert_eq!(b.stats().session_total(), 3);
    b.stats().reset_tile("t1");
    assert_eq!(b.stats().tile_count("t1"), 0);
    assert_eq!(b.stats().session_total(), 3);
    assert_eq!(b.stats().snapshot().len(), 1);
}

#[test]
fn cosmetic_filters() {
    let list = "example.com##.sponsored-box\n##[id^=\"div-gpt-ad\"]\n##.adsbygoogle\nexample.com#@#.adsbygoogle\n";
    let b = Blocker::new(&[FilterList::new("t", list)]);

    let sel = b.hidden_selectors("https://www.example.com/page");
    assert!(sel.contains(&".sponsored-box".to_string()), "{sel:?}");
    assert!(sel.contains(&"[id^=\"div-gpt-ad\"]".to_string()), "{sel:?}");
    let other = b.hidden_selectors("https://other.org/");
    assert!(!other.contains(&".sponsored-box".to_string()));

    let css = b.style_sheet_for("https://example.com/").unwrap();
    assert!(css.contains(".sponsored-box") && css.ends_with("{display:none!important}\n"));

    // Generic class rules come from classes seen in the page, honoring exceptions.
    let res = b.cosmetic_resources("https://other.org/").unwrap();
    let g = b.generic_hidden_selectors(
        "https://other.org/",
        &["adsbygoogle".into()],
        &[],
        &res.exceptions,
    );
    assert_eq!(g, vec![".adsbygoogle".to_string()]);
    let res = b.cosmetic_resources("https://example.com/").unwrap();
    let g = b.generic_hidden_selectors(
        "https://example.com/",
        &["adsbygoogle".into()],
        &[],
        &res.exceptions,
    );
    assert!(g.is_empty(), "{g:?}");
    assert!(
        b.generic_hidden_selectors("https://x.org/", &[], &[], &HashSet::new())
            .is_empty()
    );
}

#[test]
fn replace_engine_swaps_rules() {
    let b = Blocker::with_fallback();
    let url = "https://tracker.newlist.test/p.gif";
    assert!(!b.check(url, PAGE, RequestType::Image).block);
    b.replace_engine(build_engine(&[
        FilterList::fallback(),
        FilterList::new("n", "||newlist.test^\n"),
    ]));
    assert!(b.check(url, PAGE, RequestType::Image).block);
}

#[test]
fn shared_across_threads() {
    let b = std::sync::Arc::new(Blocker::with_fallback());
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let b = b.clone();
            std::thread::spawn(move || {
                b.check_for_tile(
                    &format!("t{i}"),
                    "https://ib.adnxs.com/x",
                    PAGE,
                    RequestType::Xhr,
                )
                .block
            })
        })
        .collect();
    assert!(handles.into_iter().all(|h| h.join().unwrap()));
    assert_eq!(b.stats().session_total(), 4);
}

/// 10k checks over a mix of blocked/allowed URLs with a few thousand rules loaded.
/// Release: ~40 ms (~4 µs/check). Unoptimized debug builds of adblock-rust are ~150x
/// slower, so the bound depends on the profile and is generous in both.
#[test]
fn check_is_fast() {
    let mut rules = String::new();
    for i in 0..5_000 {
        rules.push_str(&format!(
            "||ads{i}.tracker-net{}.test^\n/banner{i}/*$image\n",
            i % 97
        ));
    }
    let b = Blocker::new(&[FilterList::fallback(), FilterList::new("synthetic", rules)]);
    let urls: Vec<(String, RequestType)> = (0..100)
        .map(|i| match i % 4 {
            0 => (
                format!("https://ads{i}.tracker-net{}.test/x.js", i % 97),
                RequestType::Script,
            ),
            1 => (
                format!("https://cdn.site{i}.com/static/app.{i}.js"),
                RequestType::Script,
            ),
            2 => (
                format!("https://img.site.com/banner{i}/a.png"),
                RequestType::Image,
            ),
            _ => (
                format!("https://api.site{i}.com/v1/items?page={i}"),
                RequestType::Fetch,
            ),
        })
        .collect();

    let start = Instant::now();
    let mut blocked = 0;
    for n in 0..10_000 {
        let (url, ty) = &urls[n % urls.len()];
        blocked += usize::from(b.check(url, PAGE, *ty).block);
    }
    let elapsed = start.elapsed();
    assert_eq!(blocked, 5_000);
    let bound = if cfg!(debug_assertions) {
        Duration::from_secs(60)
    } else {
        Duration::from_secs(2)
    };
    assert!(
        elapsed < bound,
        "10k checks took {elapsed:?} (bound {bound:?})"
    );
    eprintln!("10k checks: {elapsed:?} ({:?}/check)", elapsed / 10_000);
}

#[test]
fn qwant_datadome_check_is_not_blocked() {
    // Stand-ins for the EasyPrivacy rules that otherwise catch Qwant's DataDome check.
    let b = Blocker::new(&[FilterList::fallback(), FilterList::new("privacy", "||datadome.co^$third-party
||dd.qwant.com^
")]);
    let qwant = "https://www.qwant.com/?q=hola&t=web";
    assert!(!b.check("https://dd.qwant.com/tags.js", qwant, RequestType::Script).block);
    assert!(!b.check("https://api-js.datadome.co/js/", qwant, RequestType::Xhr).block);
    // The exception is scoped to Qwant: other sites keep DataDome blocked.
    assert!(b.check("https://api-js.datadome.co/js/", PAGE, RequestType::Xhr).block);
}
