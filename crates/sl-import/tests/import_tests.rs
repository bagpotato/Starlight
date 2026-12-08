use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use serde_json::json;
use sl_core::{BookmarkKind, BookmarkNode, DEFAULT_PROFILE_ID, HistoryQuery, Store, Transition};
use sl_import::{
    BrowserKind, BrowserProfile, CHROMIUM_EPOCH_OFFSET_US, ImportControl, ImportError, ImportOptions,
    ImportProgress, ImportScope, ImportStage, chromium_us_to_unix_ms, detect_browsers_in, detect_browsers_unix, firefox_us_to_unix_ms,
    import_profile, import_profile_with,
};

fn unix_ms_to_chromium_us(ms: i64) -> i64 {
    ms * 1_000 + CHROMIUM_EPOCH_OFFSET_US
}

fn create_chromium_history_db(path: &Path, rows: &[(&str, &str, i64, i64)]) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE urls (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            url LONGVARCHAR NOT NULL,
            title LONGVARCHAR,
            visit_count INTEGER DEFAULT 0,
            typed_count INTEGER DEFAULT 0,
            last_visit_time INTEGER NOT NULL,
            hidden INTEGER DEFAULT 0
        );
        CREATE TABLE visits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            url INTEGER NOT NULL,
            visit_time INTEGER NOT NULL,
            from_visit INTEGER,
            transition INTEGER DEFAULT 0 NOT NULL
        );",
    )
    .unwrap();

    // One transaction: thousands of autocommit inserts would each fsync.
    conn.execute_batch("BEGIN").unwrap();
    for (idx, (url, title, visit_us, transition)) in rows.iter().enumerate() {
        let url_id = (idx + 1) as i64;
        conn.execute(
            "INSERT INTO urls (id, url, title, last_visit_time) VALUES (?1, ?2, ?3, ?4)",
            params![url_id, url, title, visit_us],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO visits (url, visit_time, transition) VALUES (?1, ?2, ?3)",
            params![url_id, visit_us, transition],
        )
        .unwrap();
    }
    conn.execute_batch("COMMIT").unwrap();
}

struct FfBookmark<'a> {
    id: i64,
    parent: i64,
    kind: i64,
    title: Option<&'a str>,
    guid: &'a str,
    position: i64,
    date_added: Option<i64>,
    fk: Option<i64>,
}

fn create_firefox_places_db(
    path: &Path,
    places: &[(i64, &str, Option<&str>, i64)],
    bookmarks: &[FfBookmark<'_>],
    visits: &[(i64, i64, i64)],
) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE moz_places (
            id INTEGER PRIMARY KEY,
            url LONGVARCHAR,
            title LONGVARCHAR,
            hidden INTEGER DEFAULT 0 NOT NULL
        );
        CREATE TABLE moz_bookmarks (
            id INTEGER PRIMARY KEY,
            type INTEGER,
            fk INTEGER DEFAULT NULL,
            parent INTEGER,
            position INTEGER,
            title LONGVARCHAR,
            dateAdded INTEGER,
            guid TEXT
        );
        CREATE TABLE moz_historyvisits (
            id INTEGER PRIMARY KEY,
            place_id INTEGER,
            visit_date INTEGER,
            visit_type INTEGER
        );",
    )
    .unwrap();

    for &(id, url, title, hidden) in places {
        conn.execute(
            "INSERT INTO moz_places (id, url, title, hidden) VALUES (?1, ?2, ?3, ?4)",
            params![id, url, title, hidden],
        )
        .unwrap();
    }
    for bm in bookmarks {
        conn.execute(
            "INSERT INTO moz_bookmarks (id, parent, type, title, guid, position, dateAdded, fk)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![bm.id, bm.parent, bm.kind, bm.title, bm.guid, bm.position, bm.date_added, bm.fk],
        )
        .unwrap();
    }
    for &(place_id, visit_date, visit_type) in visits {
        conn.execute(
            "INSERT INTO moz_historyvisits (place_id, visit_date, visit_type) VALUES (?1, ?2, ?3)",
            params![place_id, visit_date, visit_type],
        )
        .unwrap();
    }
}

fn max_tree_depth(nodes: &[BookmarkNode]) -> usize {
    fn walk(nodes: &[BookmarkNode], depth: usize) -> usize {
        let mut best = 0;
        for n in nodes {
            best = best.max(depth);
            if !n.children.is_empty() {
                best = best.max(walk(&n.children, depth + 1));
            }
        }
        best
    }
    walk(nodes, 1)
}

#[test]
fn timestamp_conversions() {
    // 1601-01-01 -> 0 -> invalid
    assert_eq!(chromium_us_to_unix_ms(0), None);
    assert_eq!(chromium_us_to_unix_ms(-500), None);
    // Before 1970-01-01 -> invalid
    assert_eq!(chromium_us_to_unix_ms(CHROMIUM_EPOCH_OFFSET_US - 1), None);
    // Exact Unix epoch (1970-01-01T00:00:00Z)
    assert_eq!(chromium_us_to_unix_ms(CHROMIUM_EPOCH_OFFSET_US), Some(0));
    // 2024-01-01T00:00:00Z = 1_704_067_200_000 ms
    let ms = 1_704_067_200_000i64;
    assert_eq!(chromium_us_to_unix_ms(unix_ms_to_chromium_us(ms)), Some(ms));

    assert_eq!(firefox_us_to_unix_ms(0), None);
    assert_eq!(firefox_us_to_unix_ms(-1), None);
    assert_eq!(firefox_us_to_unix_ms(ms * 1_000), Some(ms));
}

#[test]
fn detects_chrome_edge_and_firefox_profiles() {
    let temp = tempfile::tempdir().unwrap();
    let local = temp.path().join("Local");
    let appdata = temp.path().join("Roaming");

    // Chrome: Default (with Local State name) + Profile 1 (fallback dir name)
    let chrome_ud = local.join("Google/Chrome/User Data");
    fs::create_dir_all(chrome_ud.join("Default")).unwrap();
    fs::create_dir_all(chrome_ud.join("Profile 1")).unwrap();
    fs::create_dir_all(chrome_ud.join("System Profile")).unwrap(); // ignored
    fs::write(
        chrome_ud.join("Local State"),
        json!({
            "profile": {
                "info_cache": {
                    "Default": { "name": "Work" }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(chrome_ud.join("Default/Bookmarks"), "{}").unwrap();
    fs::write(chrome_ud.join("Default/History"), "").unwrap();
    fs::write(chrome_ud.join("Profile 1/Bookmarks"), "{}").unwrap();

    // Edge: Default
    let edge_ud = local.join("Microsoft/Edge/User Data");
    fs::create_dir_all(edge_ud.join("Default")).unwrap();
    fs::write(
        edge_ud.join("Local State"),
        json!({ "profile": { "info_cache": { "Default": { "name": "Personal Edge" } } } })
            .to_string(),
    )
    .unwrap();
    fs::write(edge_ud.join("Default/History"), "").unwrap();

    // Firefox: profiles.ini with IsRelative=1 and IsRelative=0
    let ff_root = appdata.join("Mozilla/Firefox");
    let ff_rel = ff_root.join("Profiles/abc.default-release");
    let ff_abs = temp.path().join("ExternalFirefoxProfile");
    fs::create_dir_all(&ff_rel).unwrap();
    fs::create_dir_all(&ff_abs).unwrap();
    fs::write(ff_rel.join("places.sqlite"), "").unwrap();
    fs::write(ff_abs.join("places.sqlite"), "").unwrap();
    fs::write(
        ff_root.join("profiles.ini"),
        format!(
            "[General]\nStartWithLastProfile=1\n\n\
             [Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\n\n\
             [Profile1]\nName=CustomAbs\nIsRelative=0\nPath={}\n",
            ff_abs.display()
        ),
    )
    .unwrap();

    let detected = detect_browsers_in(Some(&local), Some(&appdata));
    assert_eq!(detected.len(), 5);

    let chrome_default = detected
        .iter()
        .find(|p| p.browser == BrowserKind::Chrome && p.display_name == "Work")
        .unwrap();
    assert!(chrome_default.has_bookmarks && chrome_default.has_history);

    let chrome_p1 = detected
        .iter()
        .find(|p| p.browser == BrowserKind::Chrome && p.display_name == "Profile 1")
        .unwrap();
    assert!(chrome_p1.has_bookmarks && !chrome_p1.has_history);

    let edge_default = detected
        .iter()
        .find(|p| p.browser == BrowserKind::Edge)
        .unwrap();
    assert_eq!(edge_default.display_name, "Personal Edge");
    assert!(!edge_default.has_bookmarks && edge_default.has_history);

    assert!(
        detected
            .iter()
            .any(|p| p.browser == BrowserKind::Firefox && p.display_name == "default-release")
    );
    assert!(
        detected
            .iter()
            .any(|p| p.browser == BrowserKind::Firefox && p.display_name == "CustomAbs")
    );

    // Fallback scanning of Profiles/ when profiles.ini is absent
    fs::remove_file(ff_root.join("profiles.ini")).unwrap();
    let detected_fallback = detect_browsers_in(None, Some(&appdata));
    assert_eq!(detected_fallback.len(), 1);
    assert_eq!(detected_fallback[0].display_name, "abc.default-release");
}

#[test]
fn chromium_import_filters_dedupes_and_prunes_deep_trees() {
    let temp = tempfile::tempdir().unwrap();
    let local = temp.path().join("Local");
    let profile_dir = local.join("Google/Chrome/User Data/Default");
    fs::create_dir_all(&profile_dir).unwrap();

    // Build a 70-level deep nested folder chain inside bookmark_bar
    let mut deep_node = json!({
        "type": "url",
        "name": "Too Deep Bookmark",
        "url": "https://deep.example.com/70",
        "date_added": unix_ms_to_chromium_us(1_700_000_000_000).to_string()
    });
    for level in (1..=70).rev() {
        deep_node = json!({
            "type": "folder",
            "name": format!("Level {level}"),
            "children": [deep_node]
        });
    }

    let long_title = "T".repeat(1500);
    let oversized_url = format!("https://example.com/{}", "a".repeat(8200));

    let bookmarks_json = json!({
        "version": 1,
        "roots": {
            "bookmark_bar": {
                "type": "folder",
                "name": "Bookmarks bar",
                "children": [
                    {
                        "type": "url",
                        "name": long_title,
                        "url": "https://example.com/1",
                        "date_added": unix_ms_to_chromium_us(1_700_000_001_000).to_string()
                    },
                    {
                        "type": "url",
                        "name": "Duplicate URL",
                        "url": "https://example.com/1"
                    },
                    { "type": "url", "name": "JS", "url": "javascript:alert(1)" },
                    { "type": "url", "name": "File", "url": "file:///C:/Windows/win.ini" },
                    { "type": "url", "name": "Chrome", "url": "chrome://settings" },
                    { "type": "url", "name": "Edge", "url": "edge://flags" },
                    { "type": "url", "name": "Data", "url": "data:text/html,hi" },
                    { "type": "url", "name": "About", "url": "about:blank" },
                    { "type": "url", "name": "TooLong", "url": oversized_url },
                    deep_node
                ]
            },
            "other": {
                "type": "folder",
                "name": "Other bookmarks",
                "children": [
                    { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org/" }
                ]
            },
            "synced": {
                "type": "folder",
                "name": "Mobile bookmarks",
                "children": []
            }
        }
    });
    fs::write(profile_dir.join("Bookmarks"), bookmarks_json.to_string()).unwrap();

    let t1 = unix_ms_to_chromium_us(1_700_000_010_000);
    let t2 = unix_ms_to_chromium_us(1_700_000_020_000);
    create_chromium_history_db(
        &profile_dir.join("History"),
        &[
            ("https://example.com/1", "Example 1", t1, 0),          // Link
            ("https://example.com/1", "Example 1 dup", t1, 0),      // Duplicate (url, ms)
            ("https://typed.example.com/", "Typed", t2, 1 | 0x1000), // Typed with qualifier flags
            ("javascript:alert(1)", "Evil", t2, 0),                 // Skipped
            ("chrome://version", "Chrome", t2, 0),                  // Skipped
            ("https://reload.example.com/", "Reload", t2, 8),       // Reload
        ],
    );

    let profiles = detect_browsers_in(Some(&local), None);
    assert_eq!(profiles.len(), 1);

    let store = Store::open_in_memory().unwrap();
    let opts = ImportOptions {
        target_folder_name: Some("Imported Chrome".into()),
        ..ImportOptions::default()
    };
    let report = import_profile(&store, DEFAULT_PROFILE_ID, &profiles[0], &opts).unwrap();

    assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
    assert_eq!(report.bookmarks_imported, 2);
    // Skipped: 1 dup + 6 unsafe schemes + 1 oversized URL + 1 deep bookmark = 9
    assert_eq!(report.bookmarks_skipped, 9);
    assert_eq!(report.history_imported, 3);
    assert_eq!(report.history_skipped, 3);

    // Verify depth <= 64 and title truncated to 1024 chars
    let tree = store.bookmarks().tree(DEFAULT_PROFILE_ID).unwrap();
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].title, "Imported Chrome");
    assert!(max_tree_depth(&tree) <= sl_core::MAX_BOOKMARK_DEPTH);

    let bar = tree[0]
        .children
        .iter()
        .find(|n| n.title == "Bookmarks bar")
        .unwrap();
    assert_eq!(bar.children[0].kind, BookmarkKind::Bookmark);
    assert_eq!(bar.children[0].title.chars().count(), 1024);

    let hist = store
        .history()
        .query(DEFAULT_PROFILE_ID, &HistoryQuery::default())
        .unwrap();
    assert_eq!(hist.len(), 3);
    assert!(
        hist.iter()
            .any(|h| h.url == "https://typed.example.com/" && h.transition == Transition::Typed)
    );
    assert!(
        hist.iter()
            .any(|h| h.url == "https://reload.example.com/" && h.transition == Transition::Reload)
    );
}

#[test]
fn firefox_import_handles_places_hidden_separators_and_unsafe_urls() {
    let temp = tempfile::tempdir().unwrap();
    let appdata = temp.path().join("Roaming");
    let ff_profile = appdata.join("Mozilla/Firefox/Profiles/xyz.default");
    fs::create_dir_all(&ff_profile).unwrap();

    let ts_us = 1_705_000_000_000_000i64; // Unix microseconds
    create_firefox_places_db(
        &ff_profile.join("places.sqlite"),
        &[
            (1, "https://mozilla.org/", Some("Mozilla"), 0),
            (2, "https://hidden.example.com/", Some("Hidden"), 1),
            (3, "about:config", Some("About Config"), 0),
            (4, "javascript:void(0)", Some("JS"), 0),
            (5, "https://bookmark.example.com/", Some("BM"), 0),
            (6, "https://tag-item.example.com/", Some("Tagged"), 0),
        ],
        &[
            FfBookmark { id: 1, parent: 0, kind: 2, title: Some(""), guid: "root________", position: 0, date_added: None, fk: None },
            FfBookmark { id: 2, parent: 1, kind: 2, title: Some("Bookmarks Menu"), guid: "menu________", position: 0, date_added: None, fk: None },
            FfBookmark { id: 3, parent: 1, kind: 2, title: Some("Bookmarks Toolbar"), guid: "toolbar_____", position: 1, date_added: None, fk: None },
            FfBookmark { id: 4, parent: 1, kind: 2, title: Some("Other Bookmarks"), guid: "unfiled_____", position: 2, date_added: None, fk: None },
            FfBookmark { id: 5, parent: 1, kind: 2, title: Some("Tags"), guid: "tags________", position: 3, date_added: None, fk: None },
            FfBookmark { id: 10, parent: 2, kind: 1, title: Some("Mozilla"), guid: "bm_1________", position: 0, date_added: Some(ts_us), fk: Some(1) },
            FfBookmark { id: 11, parent: 2, kind: 3, title: None, guid: "sep_1_______", position: 1, date_added: None, fk: None }, // separator
            FfBookmark { id: 12, parent: 2, kind: 1, title: Some("Bad JS"), guid: "bm_2________", position: 2, date_added: Some(ts_us), fk: Some(4) },
            FfBookmark { id: 13, parent: 3, kind: 2, title: Some("Dev"), guid: "fld_1_______", position: 0, date_added: None, fk: None },
            FfBookmark { id: 14, parent: 13, kind: 1, title: Some("BM"), guid: "bm_3________", position: 0, date_added: Some(ts_us), fk: Some(5) },
            FfBookmark { id: 15, parent: 5, kind: 1, title: Some("TagEntry"), guid: "bm_4________", position: 0, date_added: Some(ts_us), fk: Some(6) }, // under tags________
        ],
        &[
            (1, ts_us, 1),          // Link
            (2, ts_us + 1_000, 2),  // hidden = 1 -> ignored by SQL WHERE
            (3, ts_us + 2_000, 1),  // about:config -> skipped
            (5, ts_us + 3_000, 3),  // Bookmark
        ],
    );

    let profiles = detect_browsers_in(None, Some(&appdata));
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].browser, BrowserKind::Firefox);

    let store = Store::open_in_memory().unwrap();
    let report = import_profile(
        &store,
        DEFAULT_PROFILE_ID,
        &profiles[0],
        &ImportOptions::default(),
    )
    .unwrap();

    assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
    assert_eq!(report.bookmarks_imported, 2);
    assert_eq!(report.folders_imported, 3); // menu, toolbar, Dev (unfiled empty, tags ignored)
    assert_eq!(report.bookmarks_skipped, 1); // Bad JS (tags________ skipped completely)
    assert_eq!(report.history_imported, 2);
    assert_eq!(report.history_skipped, 1); // about:config

    let hist = store
        .history()
        .query(DEFAULT_PROFILE_ID, &HistoryQuery::default())
        .unwrap();
    assert_eq!(hist.len(), 2);
    assert!(!hist.iter().any(|h| h.url.contains("hidden.example.com")));
    assert!(
        hist.iter()
            .any(|h| h.url == "https://bookmark.example.com/" && h.transition == Transition::Bookmark)
    );
}

#[test]
fn locked_wal_sqlite_copy_succeeds_without_touching_source() {
    let temp = tempfile::tempdir().unwrap();
    let profile_dir = temp.path().join("Default");
    fs::create_dir_all(&profile_dir).unwrap();

    let history_path = profile_dir.join("History");
    let t1 = unix_ms_to_chromium_us(1_710_000_000_000);
    let t2 = unix_ms_to_chromium_us(1_710_000_005_000);
    create_chromium_history_db(&history_path, &[("https://committed.example.com/", "Committed", t1, 0)]);

    // Switch History to WAL mode, commit one more row into the WAL, then hold an active
    // BEGIN IMMEDIATE write lock on the source DB while importing.
    let mut lock_conn = Connection::open(&history_path).unwrap();
    lock_conn
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    lock_conn
        .execute(
            "INSERT INTO urls (id, url, title, last_visit_time) VALUES (2, 'https://wal.example.com/', 'WAL Row', ?1)",
            [t2],
        )
        .unwrap();
    lock_conn
        .execute(
            "INSERT INTO visits (url, visit_time, transition) VALUES (2, ?1, 1)",
            [t2],
        )
        .unwrap();

    let tx = lock_conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    tx.execute(
        "INSERT INTO urls (id, url, title, last_visit_time) VALUES (3, 'https://uncommitted.example.com/', 'Uncommitted', ?1)",
        [t2 + 1_000],
    )
    .unwrap();

    let before_bytes = fs::read(&history_path).unwrap();
    let before_mtime = fs::metadata(&history_path).unwrap().modified().unwrap();

    let source = BrowserProfile {
        browser: BrowserKind::Edge,
        id: "edge:Default".into(),
        display_name: "Default".into(),
        path: profile_dir.clone(),
        has_bookmarks: false,
        has_history: true,
    };

    let store = Store::open_in_memory().unwrap();
    let report = import_profile(
        &store,
        DEFAULT_PROFILE_ID,
        &source,
        &ImportOptions {
            scope: ImportScope {
                bookmarks: false,
                history: true,
            },
            ..ImportOptions::default()
        },
    )
    .unwrap();

    assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
    assert_eq!(report.history_imported, 2);

    let after_bytes = fs::read(&history_path).unwrap();
    let after_mtime = fs::metadata(&history_path).unwrap().modified().unwrap();
    assert_eq!(before_bytes, after_bytes);
    assert_eq!(before_mtime, after_mtime);

    drop(tx);
    drop(lock_conn);
}

#[test]
fn enforces_caps_private_profile_rejection_partial_errors_and_ignores_sensitive_files() {
    let temp = tempfile::tempdir().unwrap();
    let profile_dir = temp.path().join("Default");
    fs::create_dir_all(&profile_dir).unwrap();

    // Plant malformed sensitive files that must NEVER be touched or parsed
    for sensitive in [
        "Cookies",
        "Login Data",
        "Web Data",
        "logins.json",
        "key4.db",
        "cookies.sqlite",
    ] {
        fs::write(profile_dir.join(sensitive), b"\x00\xffCORRUPT_DO_NOT_READ").unwrap();
    }

    let base_us = unix_ms_to_chromium_us(1_720_000_000_000);
    create_chromium_history_db(
        &profile_dir.join("History"),
        &[
            ("https://a.example.com/", "A", base_us, 0),
            ("https://b.example.com/", "B", base_us + 1_000, 0),
            ("https://c.example.com/", "C", base_us + 2_000, 0),
        ],
    );
    // Intentionally omit `Bookmarks` to test partial-import resilience.

    let source = BrowserProfile {
        browser: BrowserKind::Chrome,
        id: "chrome:Default".into(),
        display_name: "Default".into(),
        path: PathBuf::from(&profile_dir),
        has_bookmarks: false,
        has_history: true,
    };

    let store = Store::open_in_memory().unwrap();

    // 1. Private profile must be rejected
    let priv_profile = store.profiles().create("Incognito", true).unwrap();
    let err = import_profile(&store, &priv_profile.id, &source, &ImportOptions::default())
        .unwrap_err();
    assert!(matches!(err, ImportError::PrivateProfile(_)));
    assert_eq!(err.code(), "privateProfile");

    // 2. Missing profile must return NotFound
    let err = import_profile(&store, "nonexistent", &source, &ImportOptions::default())
        .unwrap_err();
    assert!(matches!(err, ImportError::NotFound(_)));
    assert_eq!(err.code(), "notFound");

    // 3. max_history_rows cap + missing Bookmarks recorded as non-fatal error
    let report = import_profile(
        &store,
        DEFAULT_PROFILE_ID,
        &source,
        &ImportOptions {
            max_history_rows: 2,
            ..ImportOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.errors.len(), 1);
    assert!(report.errors[0].contains("bookmarks:"));
    assert_eq!(report.history_imported, 2);

    let hist = store
        .history()
        .query(DEFAULT_PROFILE_ID, &HistoryQuery::default())
        .unwrap();
    assert_eq!(hist.len(), 2);
    assert_eq!(hist[0].url, "https://c.example.com/");
    assert_eq!(hist[1].url, "https://b.example.com/");
}

fn chromium_profile_with_history(root: &Path, rows: usize) -> BrowserProfile {
    let profile_dir = root.join("Default");
    fs::create_dir_all(&profile_dir).unwrap();
    let base = unix_ms_to_chromium_us(1_730_000_000_000);
    let urls: Vec<String> = (0..rows).map(|i| format!("https://site{i}.example/")).collect();
    let data: Vec<(&str, &str, i64, i64)> =
        urls.iter().enumerate().map(|(i, u)| (u.as_str(), "T", base + i as i64 * 1_000_000, 0)).collect();
    create_chromium_history_db(&profile_dir.join("History"), &data);
    fs::write(
        profile_dir.join("Bookmarks"),
        json!({"roots": {"bookmark_bar": {"type": "folder", "name": "Bar", "children": [
            {"type": "url", "name": "A", "url": "https://a.example/"}
        ]}}})
        .to_string(),
    )
    .unwrap();
    BrowserProfile {
        browser: BrowserKind::Chrome,
        id: "chrome:Default".into(),
        display_name: "Default".into(),
        path: profile_dir,
        has_bookmarks: true,
        has_history: true,
    }
}

#[test]
fn shared_store_import_reports_progress_in_batches() {
    use std::sync::Mutex;
    let temp = tempfile::tempdir().unwrap();
    let rows = sl_import::HISTORY_BATCH * 2 + 7;
    let source = chromium_profile_with_history(temp.path(), rows);
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let seen = Mutex::new(Vec::new());
    let progress = |p: &ImportProgress| seen.lock().unwrap().push(*p);
    let ctl = ImportControl { cancel: None, progress: Some(&progress) };
    let report = import_profile_with(&store, DEFAULT_PROFILE_ID, &source, &ImportOptions::default(), &ctl).unwrap();
    assert_eq!(report.history_imported, rows);
    assert_eq!(report.bookmarks_imported, 1);
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.first().unwrap().stage, ImportStage::Bookmarks);
    let history: Vec<_> = seen.iter().filter(|p| p.stage == ImportStage::History).collect();
    // start + one per batch (2 full + the remainder)
    assert_eq!(history.len(), 4, "{history:?}");
    assert!(history.iter().all(|p| p.total == Some(rows)));
    assert_eq!(history.last().unwrap().done, rows);
    assert_eq!(seen.last().unwrap().stage, ImportStage::Done);
}

#[test]
fn cancelled_import_stops_at_a_batch_boundary() {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    let temp = tempfile::tempdir().unwrap();
    let rows = sl_import::HISTORY_BATCH * 3;
    let source = chromium_profile_with_history(temp.path(), rows);
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let cancel = AtomicBool::new(false);
    // Cancel as soon as the first history batch is written.
    let progress = |p: &ImportProgress| {
        if p.stage == ImportStage::History && p.done > 0 {
            cancel.store(true, Ordering::Relaxed);
        }
    };
    let ctl = ImportControl { cancel: Some(&cancel), progress: Some(&progress) };
    let err = import_profile_with(&store, DEFAULT_PROFILE_ID, &source, &ImportOptions::default(), &ctl).unwrap_err();
    assert!(matches!(err, ImportError::Cancelled));
    assert_eq!(err.code(), "cancelled");
    let store = store.into_inner().unwrap();
    let written = store
        .history()
        .query(DEFAULT_PROFILE_ID, &HistoryQuery { limit: Some(1000), ..Default::default() })
        .unwrap()
        .len();
    assert_eq!(written, sl_import::HISTORY_BATCH, "only the first batch is kept");

    // Cancelled before it starts: nothing is written at all.
    let fresh = Store::open_in_memory().unwrap();
    let pre = AtomicBool::new(true);
    let ctl = ImportControl { cancel: Some(&pre), progress: None };
    assert!(matches!(
        import_profile_with(&fresh, DEFAULT_PROFILE_ID, &source, &ImportOptions::default(), &ctl),
        Err(ImportError::Cancelled)
    ));
    assert!(fresh.bookmarks().search(DEFAULT_PROFILE_ID, "a.example", 10).unwrap_or_default().is_empty());
}

#[test]
fn firefox_detection_rejects_traversal_unc_oversized_and_disambiguates_ids() {
    let temp = tempfile::tempdir().unwrap();
    let local = temp.path().join("Local");
    let appdata = temp.path().join("Roaming");

    let ff_root = appdata.join("Mozilla/Firefox");
    let ff_1 = ff_root.join("Profiles/p1/default");
    let ff_2 = temp.path().join("External/default");
    let ff_outside = temp.path().join("OutsideFirefox");
    fs::create_dir_all(&ff_1).unwrap();
    fs::create_dir_all(&ff_2).unwrap();
    fs::create_dir_all(&ff_outside).unwrap();
    fs::write(ff_1.join("places.sqlite"), "").unwrap();
    fs::write(ff_2.join("places.sqlite"), "").unwrap();
    fs::write(ff_outside.join("places.sqlite"), "").unwrap();

    // Oversized Local State (> 4 MiB) is ignored safely without failing Chrome detection.
    let chrome_dir = local.join("Google/Chrome/User Data/Default");
    fs::create_dir_all(&chrome_dir).unwrap();
    fs::write(chrome_dir.join("Bookmarks"), "{}").unwrap();
    fs::write(
        local.join("Google/Chrome/User Data/Local State"),
        vec![b' '; 4 * 1024 * 1024 + 64],
    )
    .unwrap();

    fs::write(
        ff_root.join("profiles.ini"),
        format!(
            "[Profile0]\nName=First\nIsRelative=1\nPath=Profiles/p1/default\n\n\
             [Profile1]\nName=Second\nIsRelative=0\nPath={}\n\n\
             [Profile2]\nName=Traversal\nIsRelative=1\nPath=../../OutsideFirefox\n\n\
             [Profile3]\nName=UncLeak\nIsRelative=0\nPath=\\\\192.0.2.1\\share\\evil\n\n\
             [Profile4]\nName=Ads\nIsRelative=0\nPath={}:stream\n",
            ff_2.display(),
            ff_outside.display(),
        ),
    )
    .unwrap();

    let detected = detect_browsers_in(Some(&local), Some(&appdata));
    let ff_profiles: Vec<_> = detected
        .iter()
        .filter(|p| p.browser == BrowserKind::Firefox)
        .collect();
    assert_eq!(ff_profiles.len(), 2, "{ff_profiles:?}");
    let ids: Vec<&str> = ff_profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["firefox:default", "firefox:default-2"]);

    let chrome = detected
        .iter()
        .find(|p| p.browser == BrowserKind::Chrome)
        .unwrap();
    assert_eq!(chrome.display_name, "Default", "oversized Local State falls back to dir name");

    // Oversized profiles.ini (> 4 MiB) is ignored rather than read into memory.
    fs::write(ff_root.join("profiles.ini"), vec![b'#'; 4 * 1024 * 1024 + 64]).unwrap();
    let detected_oversized_ini = detect_browsers_in(None, Some(&appdata));
    assert!(detected_oversized_ini.is_empty());
}

#[test]
fn transition_mappings_cover_chromium_qualifiers_and_firefox_reload() {
    let temp = tempfile::tempdir().unwrap();
    let chrome_dir = temp.path().join("ChromeDefault");
    let ff_dir = temp.path().join("FfDefault");
    fs::create_dir_all(&chrome_dir).unwrap();
    fs::create_dir_all(&ff_dir).unwrap();

    let t = unix_ms_to_chromium_us(1_735_000_000_000);
    create_chromium_history_db(
        &chrome_dir.join("History"),
        &[
            ("https://redirect-client.example/", "RC", t, 0x4000_0000),
            ("https://redirect-server.example/", "RS", t + 1_000, 0x8000_0000u32 as i64),
            ("https://back-fwd.example/", "BF", t + 2_000, 0x0100_0000),
            ("https://generated.example/", "G", t + 3_000, 5),
            ("https://autotoplevel.example/", "AT", t + 4_000, 6),
        ],
    );
    let chrome_profile = BrowserProfile {
        browser: BrowserKind::Chrome,
        id: "chrome:Default".into(),
        display_name: "Default".into(),
        path: chrome_dir,
        has_bookmarks: false,
        has_history: true,
    };

    let ff_t = 1_735_000_000_000_000i64;
    create_firefox_places_db(
        &ff_dir.join("places.sqlite"),
        &[(1, "https://ff-reload.example/", Some("Reload"), 0)],
        &[],
        &[(1, ff_t, 9)],
    );
    let ff_profile = BrowserProfile {
        browser: BrowserKind::Firefox,
        id: "firefox:default".into(),
        display_name: "default".into(),
        path: ff_dir,
        has_bookmarks: false,
        has_history: true,
    };

    let store = Store::open_in_memory().unwrap();
    let opts = ImportOptions {
        scope: ImportScope {
            bookmarks: false,
            history: true,
        },
        ..ImportOptions::default()
    };
    import_profile(&store, DEFAULT_PROFILE_ID, &chrome_profile, &opts).unwrap();
    import_profile(&store, DEFAULT_PROFILE_ID, &ff_profile, &opts).unwrap();

    let hist = store
        .history()
        .query(DEFAULT_PROFILE_ID, &HistoryQuery::default())
        .unwrap();
    let find = |u: &str| hist.iter().find(|h| h.url == u).unwrap().transition;
    assert_eq!(find("https://redirect-client.example/"), Transition::Redirect);
    assert_eq!(find("https://redirect-server.example/"), Transition::Redirect);
    assert_eq!(find("https://back-fwd.example/"), Transition::BackForward);
    assert_eq!(find("https://generated.example/"), Transition::Generated);
    assert_eq!(find("https://autotoplevel.example/"), Transition::Other);
    assert_eq!(find("https://ff-reload.example/"), Transition::Reload);
}

#[test]
fn detects_linux_layout_with_flatpak_firefox() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let config = home.join(".config");
    let chrome = config.join("google-chrome");
    fs::create_dir_all(chrome.join("Default")).unwrap();
    fs::write(
        chrome.join("Local State"),
        json!({ "profile": { "info_cache": { "Default": { "name": "Linux" } } } }).to_string(),
    )
    .unwrap();
    fs::write(chrome.join("Default/Bookmarks"), "{}").unwrap();

    let ff = home.join(".var/app/org.mozilla.firefox/.mozilla/firefox");
    fs::create_dir_all(ff.join("x.default")).unwrap();
    fs::write(ff.join("x.default/places.sqlite"), "").unwrap();
    fs::write(ff.join("profiles.ini"), "[Profile0]\nName=flat\nIsRelative=1\nPath=x.default\n").unwrap();

    let detected = detect_browsers_unix(Some(&home), Some(&config));
    assert!(detected.iter().any(|p| p.browser == BrowserKind::Chrome && p.display_name == "Linux" && p.has_bookmarks));
    assert!(detected.iter().any(|p| p.browser == BrowserKind::Firefox && p.display_name == "flat"));
    assert!(!detected.iter().any(|p| p.browser == BrowserKind::Edge));
    assert!(detect_browsers_unix(None, None).is_empty());
}
