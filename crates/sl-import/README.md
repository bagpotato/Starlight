# `sl-import`

Browser profile detection and safe one-way bookmarks/history import for Starlight.

## Supported Browsers

- **Google Chrome** (`%LOCALAPPDATA%/Google/Chrome/User Data`)
- **Microsoft Edge** (`%LOCALAPPDATA%/Microsoft/Edge/User Data`)
- **Mozilla Firefox** (`%APPDATA%/Mozilla/Firefox`)

## Public API

- `detect_browsers() -> Vec<BrowserProfile>`
- `detect_browsers_in(local_app_data: Option<&Path>, app_data: Option<&Path>) -> Vec<BrowserProfile>`
- `import_profile(store: &Store, target_profile_id: &str, source: &BrowserProfile, options: &ImportOptions) -> Result<ImportReport>`
- `chromium_us_to_unix_ms(us: i64) -> Option<i64>`
- `firefox_us_to_unix_ms(us: i64) -> Option<i64>`

### Key Types

- `BrowserKind` (`Chrome`, `Edge`, `Firefox`)
- `BrowserProfile` (`browser`, `id`, `displayName`, `path`, `hasBookmarks`, `hasHistory`)
- `ImportScope` (`bookmarks`, `history` — both `true` by default)
- `ImportOptions` (`scope`, `maxHistoryRows`, `maxBookmarks`, `maxBookmarkDepth`, `targetFolderName`)
- `ImportReport` (`browser`, `profileName`, `bookmarksImported`, `foldersImported`, `bookmarksSkipped`, `historyImported`, `historySkipped`, `errors`)
- `ImportError` with `ImportError::code() -> &'static str`

## Safety & Guarantees

- **Zero modification of source browsers**: SQLite files (`History`, `places.sqlite`) and their `-wal`/`-shm` sidecars are copied to a temporary directory before opening read-only.
- **No sensitive files touched**: `Cookies`, `Login Data`, `Web Data`, `logins.json`, `key4.db`, and `cookies.sqlite` are never opened, read, or queried.
- **URL & depth hardening**: Only `http:` / `https:` URLs (`<= 8192` bytes) are imported; titles are truncated cleanly to `<= 1024` characters; folder trees deeper than `max_bookmark_depth` (clamped to `sl_core::MAX_BOOKMARK_DEPTH`) are pruned iteratively without stack overflow or failing `Store::bookmarks().import()`.
- **Private profile protection**: Importing into a private Starlight profile fails immediately with `ImportError::PrivateProfile`.
- **Partial resilience**: Missing or malformed per-stage files (e.g., missing `Bookmarks` when `History` is present) are recorded in `ImportReport::errors` while remaining stages proceed.
