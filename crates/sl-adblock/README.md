# sl-adblock

Native ad/tracker blocker for Starlight (PLAN.md §7, "Bloqueador"). A small wrapper over
Brave's [`adblock`](https://crates.io/crates/adblock) 0.13.6 (adblock-rust, **MPL-2.0**,
used unmodified as a crates.io dependency). It is built without the `single-thread`
feature, so `Engine` and `Blocker` are `Send + Sync`.

Filter lists are downloaded at runtime and never shipped: EasyList and EasyPrivacy from
`https://easylist.to/easylist/{easylist,easyprivacy}.txt`, and optionally EasyList Spanish
from `https://easylist-downloads.adblockplus.org/easylistspanish.txt`. The built-in
`src/fallback.txt` is a small list written for Starlight so blocking works offline on the
first run. It is always compiled in, alongside whatever has been downloaded.

## Integration API (for `sl-engine` / `sl-shell`)

```rust
use sl_adblock::{Blocker, ListSource, Updater, request_type_from_raw};

// Startup: sync and fast, served from <data>/engine.bin when it is fresh.
let data = local_app_data.join("Starlight").join("adblock");
let updater = Updater::new(fetcher, &data, ListSource::defaults(spanish))?; // fetcher: impl HttpFetcher
let (engine, _origin) = updater.load_engine();
let blocker = Arc::new(Blocker::from_engine(engine));
blocker.set_enabled(settings.adblock_enabled);
blocker.set_allowed_sites(&settings.adblock_allowlist);      // persist with allowed_sites()

// Background on tokio: checks lists that are due (honours "! Expires", default 4 days),
// recompiles in spawn_blocking and hot-swaps the engine.
tokio::spawn(async move { updater.update_and_reload(&blocker2, false).await });
```

### WebView2 network hook (per tile)

```rust
webview.AddWebResourceRequestedFilterWithRequestSourceKinds(
    w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL)?;      // ICoreWebView2_22

// add_WebResourceRequested handler:
let ty = request_type_from_raw(args.ResourceContext()?.0, is_main_frame);
let d = blocker.check_for_tile(&tile_id, &request_uri, &tile_top_level_url, ty);
if d.block {
    // Use d.redirect (a data: URL) if it is Some. Otherwise return an empty 403:
    args.SetResponse(env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?)?;
    emit("tile.adblock", { id, blocked: blocker.stats().tile_count(&tile_id) });
} else if let Some(u) = d.rewritten_url { /* optional: $removeparam */ }
```

- `source_url` is the tile's current top-level URL. It is used for third-party
  detection and for the allowlist lookup.
- `is_main_frame` is true when a `Document` request is the tile's own pending navigation.
  Iframes map to `Subdocument`.
- Call `blocker.stats().reset_tile(id)` on top-level `NavigationStarting`, and
  `remove_tile(id)` when the tile is destroyed. `session_total()` gives the session-wide
  badge count.
- Requests to `data:`, `blob:`, `starlight:` and other non-http(s)/ws(s) URLs are never
  blocked.

### Cosmetic filtering (at document start)

- `blocker.style_sheet_for(url) -> Option<String>`: CSS to inject with
  `AddScriptToExecuteOnDocumentCreated`, or on `NavigationStarting`.
- `blocker.hidden_selectors(url)` / `cosmetic_resources(url)`: full data, including
  `exceptions`, `generichide`, `procedural_actions` and `injected_script`.
- `blocker.generic_hidden_selectors(url, classes, ids, &exceptions)`: for classes and ids
  reported by an injected MutationObserver.

Every call returns empty or `None` when the blocker is disabled or the site is allowlisted.

### Per-site exceptions and the global switch

`allow_site(host_or_url)` stores a normalized host: lowercase, punycode, no `www.` and no
trailing dot. An entry also covers its subdomains. Related calls: `disallow_site`,
`is_site_allowed`, `set_enabled(bool)`.

## Updater

- `HttpFetcher` is a trait (`async fn fetch(FetchRequest) -> Result<FetchResponse, FetchError>`).
  Tests inject a scripted fake. The `http` feature adds `http::ReqwestFetcher`, which is
  HTTPS-only, uses SChannel and streams the body with a size cap.
- Each request is conditional, using `If-None-Match` and `If-Modified-Since`. Limits:
  16 MiB maximum size, 30 s timeout (`UpdaterConfig`), and only `https://` URLs.
- Before a download is accepted it must pass these checks: valid UTF-8, no NUL bytes, not
  HTML, an `[Adblock …]` or `!` header, at least `min_rules` rules, and no shrinkage below
  50% of the previous rule count.
- Storage is `<data>/lists/<id>.list`: one JSON metadata line followed by the list text,
  replaced together by a single atomic rename (temp file, fsync, rename). Any failure keeps
  the previous list.
- The engine cache is `<data>/engine.bin`, tagged with `CACHE_FORMAT_VERSION`, the
  sl-adblock and adblock-rust versions, and an FNV-1a fingerprint of the compiled lists. A
  stale or corrupt cache is deleted and rebuilt.

## Performance

In release builds, `check` takes about 4 µs per request; the test `check_is_fast` runs 10k
checks with about 10k rules loaded. Unoptimized dev builds of adblock-rust are about 150×
slower. A `[profile.dev.package.adblock] opt-level = 3` override in the root `Cargo.toml`
is recommended.
