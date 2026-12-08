//! Browser profile detection for Chrome, Edge, and Firefox.
//!
//! Only inspects profile metadata (`Local State`, `profiles.ini`) and checks the presence of
//! bookmarks/history files (`Bookmarks`, `History`, `places.sqlite`). Never reads or touches
//! sensitive credential/cookie stores (`Cookies`, `Login Data`, `Web Data`, `logins.json`,
//! `key4.db`, `cookies.sqlite`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::{BrowserKind, BrowserProfile};

/// Detects installed Chrome, Edge, and Firefox profiles using `%LOCALAPPDATA%` and `%APPDATA%`.
#[cfg(windows)]
pub fn detect_browsers() -> Vec<BrowserProfile> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    detect_browsers_in(local.as_deref(), appdata.as_deref())
}

/// Detects installed Chrome, Edge, and Firefox profiles in the XDG / home folders
/// (`~/.config/google-chrome`, `~/.config/microsoft-edge`, `~/.mozilla/firefox`, or the
/// Snap / Flatpak copies of Firefox).
#[cfg(not(windows))]
pub fn detect_browsers() -> Vec<BrowserProfile> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.as_ref().map(|h| h.join(".config")));
    detect_browsers_unix(home.as_deref(), config.as_deref())
}

/// [`detect_browsers`] on Unix with explicit `$HOME` and `$XDG_CONFIG_HOME` roots.
pub fn detect_browsers_unix(home: Option<&Path>, config: Option<&Path>) -> Vec<BrowserProfile> {
    let mut profiles = Vec::new();
    if let Some(config) = config {
        detect_chromium_family(BrowserKind::Chrome, &config.join("google-chrome"), &mut profiles);
        detect_chromium_family(BrowserKind::Edge, &config.join("microsoft-edge"), &mut profiles);
    }
    if let Some(home) = home {
        let candidates = [
            home.join(".mozilla").join("firefox"),
            home.join("snap").join("firefox").join("common").join(".mozilla").join("firefox"),
            home.join(".var").join("app").join("org.mozilla.firefox").join(".mozilla").join("firefox"),
        ];
        if let Some(dir) = candidates.iter().find(|d| d.join("profiles.ini").is_file()) {
            detect_firefox(dir, &mut profiles);
        }
    }
    profiles
}

/// Detects Chrome, Edge, and Firefox profiles under explicit `local_app_data` and `app_data` roots.
pub fn detect_browsers_in(local_app_data: Option<&Path>, app_data: Option<&Path>) -> Vec<BrowserProfile> {
    let mut profiles = Vec::new();
    if let Some(local) = local_app_data {
        detect_chromium_family(
            BrowserKind::Chrome,
            &local.join("Google").join("Chrome").join("User Data"),
            &mut profiles,
        );
        detect_chromium_family(
            BrowserKind::Edge,
            &local.join("Microsoft").join("Edge").join("User Data"),
            &mut profiles,
        );
    }
    if let Some(appdata) = app_data {
        detect_firefox(&appdata.join("Mozilla").join("Firefox"), &mut profiles);
    }
    profiles
}

fn detect_chromium_family(browser: BrowserKind, user_data_dir: &Path, out: &mut Vec<BrowserProfile>) {
    let Ok(entries) = std::fs::read_dir(user_data_dir) else {
        return;
    };

    let info_cache = read_chromium_info_cache(&user_data_dir.join("Local State"));
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let is_dir = e.file_type().ok()?.is_dir();
            if !is_dir {
                return None;
            }
            let name = e.file_name().to_str()?.to_owned();
            if name == "Default" || name.starts_with("Profile ") {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    for (dir_name, path) in dirs {
        if !crate::is_regular_dir(&path) {
            continue;
        }
        let has_bookmarks = crate::is_regular_file(&path.join("Bookmarks"));
        let has_history = crate::is_regular_file(&path.join("History"));
        if !has_bookmarks && !has_history {
            continue;
        }
        let display_name = info_cache
            .get(&dir_name)
            .cloned()
            .unwrap_or_else(|| dir_name.clone());
        out.push(BrowserProfile {
            browser,
            id: format!("{}:{dir_name}", browser.as_str()),
            display_name,
            path,
            has_bookmarks,
            has_history,
        });
    }
}

fn read_chromium_info_cache(local_state_path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(raw) = crate::read_bounded_utf8(local_state_path, crate::MAX_META_BYTES) else {
        return map;
    };
    let Ok(json) = serde_json::from_str::<Value>(&raw) else {
        return map;
    };
    let Some(cache) = json
        .get("profile")
        .and_then(|p| p.get("info_cache"))
        .and_then(Value::as_object)
    else {
        return map;
    };
    for (dir_name, info) in cache {
        if let Some(name) = info.get("name").and_then(Value::as_str) {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                map.insert(dir_name.clone(), trimmed.to_owned());
            }
        }
    }
    map
}

#[derive(Default)]
struct IniProfile {
    name: Option<String>,
    path: Option<String>,
    is_relative: bool,
}

fn detect_firefox(firefox_dir: &Path, out: &mut Vec<BrowserProfile>) {
    if !crate::is_regular_dir(firefox_dir) {
        return;
    }
    let ini_path = firefox_dir.join("profiles.ini");
    if let Ok(contents) = crate::read_bounded_utf8(&ini_path, crate::MAX_META_BYTES) {
        let parsed = parse_firefox_profiles_ini(firefox_dir, &contents);
        let mut seen_paths = HashSet::new();
        let mut seen_ids = HashSet::new();
        for (idx, (display_name, path)) in parsed.into_iter().enumerate() {
            if !seen_paths.insert(path.clone()) || !crate::is_regular_dir(&path) {
                continue;
            }
            let has_places = crate::is_regular_file(&path.join("places.sqlite"));
            if !has_places {
                continue;
            }
            let dir_slug = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .map_or_else(|| format!("profile-{idx}"), str::to_owned);
            let base_id = format!("firefox:{dir_slug}");
            let id = if seen_ids.insert(base_id.clone()) {
                base_id
            } else {
                let mut suffix = 2usize;
                loop {
                    let candidate = format!("firefox:{dir_slug}-{suffix}");
                    if seen_ids.insert(candidate.clone()) {
                        break candidate;
                    }
                    suffix += 1;
                }
            };
            out.push(BrowserProfile {
                browser: BrowserKind::Firefox,
                id,
                display_name,
                path,
                has_bookmarks: has_places,
                has_history: has_places,
            });
        }
        return;
    }

    // Fallback when `profiles.ini` is absent: scan `Profiles/`.
    let profiles_dir = firefox_dir.join("Profiles");
    if !crate::is_regular_dir(&profiles_dir) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&profiles_dir) else {
        return;
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            if !e.file_type().ok()?.is_dir() {
                return None;
            }
            let name = e.file_name().to_str()?.to_owned();
            Some((name, e.path()))
        })
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    for (dir_name, path) in dirs {
        if !crate::is_regular_dir(&path) {
            continue;
        }
        let has_places = crate::is_regular_file(&path.join("places.sqlite"));
        if !has_places {
            continue;
        }
        out.push(BrowserProfile {
            browser: BrowserKind::Firefox,
            id: format!("firefox:{dir_name}"),
            display_name: dir_name,
            path,
            has_bookmarks: has_places,
            has_history: has_places,
        });
    }
}

fn parse_firefox_profiles_ini(firefox_dir: &Path, contents: &str) -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut current: Option<IniProfile> = None;

    let flush = |section: Option<IniProfile>, results: &mut Vec<(String, PathBuf)>| {
        let Some(p) = section else {
            return;
        };
        let Some(raw_path) = p.path.filter(|s| !s.trim().is_empty()) else {
            return;
        };
        if raw_path.chars().any(char::is_control) {
            return;
        }
        let resolved = if p.is_relative {
            let trimmed = raw_path.trim_end_matches(['/', '\\']);
            if trimmed.is_empty() || trimmed.starts_with(['/', '\\']) {
                return;
            }
            let mut buf = firefox_dir.to_path_buf();
            for part in trimmed.split(['/', '\\']) {
                if part.is_empty() || part == "." || part == ".." || part.contains(':') {
                    return;
                }
                buf.push(part);
            }
            let Some(buf_str) = buf.to_str() else {
                return;
            };
            let Ok(canon) = sl_core::resolve_under_root(buf_str, firefox_dir) else {
                return;
            };
            canon
        } else {
            let Ok(validated) = sl_core::validate_local_path(&raw_path) else {
                return;
            };
            validated
        };
        let display_name = p
            .name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                resolved
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(str::to_owned)
            })
            .unwrap_or(raw_path);
        results.push((display_name, resolved));
    };

    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            flush(current.take(), &mut results);
            let section_name = &line[1..line.len() - 1];
            if section_name.len() > "Profile".len()
                && section_name[.."Profile".len()].eq_ignore_ascii_case("Profile")
            {
                current = Some(IniProfile {
                    name: None,
                    path: None,
                    is_relative: true,
                });
            }
            continue;
        }
        let Some(section) = current.as_mut() else {
            continue;
        };
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        if key.eq_ignore_ascii_case("Name") {
            section.name = Some(val.to_owned());
        } else if key.eq_ignore_ascii_case("Path") {
            section.path = Some(val.to_owned());
        } else if key.eq_ignore_ascii_case("IsRelative") {
            section.is_relative = val != "0";
        }
    }
    flush(current, &mut results);
    results
}
