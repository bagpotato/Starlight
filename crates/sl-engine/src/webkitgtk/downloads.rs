//! Downloads of every tile session: saved under the user's Downloads folder with a
//! unique name, reported as `download.progress` (on start, at most 4 times/s while
//! receiving, and on every state change). Ids are unique across runs (they are
//! also the sl-core download ids).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use sl_ipc::{DownloadProgress, DownloadState, Event};
use webkit6::glib;

use super::Shared;

const DOWNLOAD_EVENT_INTERVAL: Duration = Duration::from_millis(250);

/// The user's Downloads folder (XDG), else `~/Downloads`, else the home folder.
pub fn downloads_dir() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Downloads)
        .unwrap_or_else(|| glib::home_dir().join("Downloads"))
}

/// Keeps only a safe file name: no separators, no leading dots, bounded length.
pub fn sanitize_file_name(suggested: &str) -> String {
    let base = suggested.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let mut name: String = cleaned.chars().take(200).collect();
    if name.is_empty() {
        name = "descarga".to_owned();
    }
    name
}

/// `dir/name`, or `dir/name (n).ext` if taken.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_owned(), format!(".{e}")),
        _ => (name.to_owned(), String::new()),
    };
    (1..10_000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

fn snapshot(d: &webkit6::Download, id: &str, tile: Option<&str>, state: DownloadState) -> Event {
    let total = d.response().map(|r| r.content_length()).filter(|n| *n > 0);
    Event::DownloadProgress(DownloadProgress {
        id: id.to_owned(),
        url: d.request().and_then(|r| r.uri()).map(|u| u.to_string()).unwrap_or_default(),
        file: d
            .destination()
            .and_then(|u| glib::filename_from_uri(&u).ok().map(|(p, _)| p.to_string_lossy().into_owned()))
            .unwrap_or_default(),
        received: d.received_data_length(),
        total,
        state,
        tile_id: tile.map(str::to_owned),
    })
}

/// Hooks `download-started` of a network session.
pub fn attach(session: &webkit6::NetworkSession, shared: &Rc<Shared>) {
    let weak: Weak<Shared> = Rc::downgrade(shared);
    session.connect_download_started(move |_, d| {
        let Some(s) = weak.upgrade() else { return };
        let n = s.next_download.get() + 1;
        s.next_download.set(n);
        let id = format!("dl-{}-{n}", s.run_id);
        let tile = d.web_view().and_then(|v| s.tile_of_view(&v));
        tracing::info!(%id, ?tile, "descarga iniciada");

        d.connect_decide_destination(|d, suggested| {
            let dir = downloads_dir();
            if let Err(e) = std::fs::create_dir_all(&dir) {
                tracing::warn!(dir = %dir.display(), "carpeta de descargas: {e}");
            }
            let path = unique_path(&dir, &sanitize_file_name(suggested));
            d.set_allow_overwrite(false);
            d.set_destination(&path.to_string_lossy());
            true
        });
        let (w, id2, t2) = (weak.clone(), id.clone(), tile.clone());
        d.connect_created_destination(move |d, _| {
            if let Some(s) = w.upgrade() {
                s.emit(snapshot(d, &id2, t2.as_deref(), DownloadState::InProgress));
            }
        });
        let last = Rc::new(Cell::new(Instant::now()));
        let (w, id2, t2) = (weak.clone(), id.clone(), tile.clone());
        d.connect_received_data(move |d, _| {
            if last.get().elapsed() >= DOWNLOAD_EVENT_INTERVAL
                && let Some(s) = w.upgrade()
            {
                last.set(Instant::now());
                s.emit(snapshot(d, &id2, t2.as_deref(), DownloadState::InProgress));
            }
        });
        let (w, id2, t2) = (weak.clone(), id.clone(), tile.clone());
        d.connect_finished(move |d| {
            if let Some(s) = w.upgrade() {
                s.emit(snapshot(d, &id2, t2.as_deref(), DownloadState::Completed));
            }
        });
        let (w, id2, t2) = (weak.clone(), id, tile);
        d.connect_failed(move |d, e| {
            tracing::info!(id = %id2, "descarga interrumpida: {e}");
            if let Some(s) = w.upgrade() {
                s.emit(snapshot(d, &id2, t2.as_deref(), DownloadState::Interrupted));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_sanitized() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_file_name("..hidden"), "hidden");
        assert_eq!(sanitize_file_name("a:b*c?.txt"), "a_b_c_.txt");
        assert_eq!(sanitize_file_name(""), "descarga");
        assert_eq!(sanitize_file_name("  "), "descarga");
        assert_eq!(sanitize_file_name(&"x".repeat(500)).len(), 200);
    }

    #[test]
    fn unique_names() {
        let dir = std::env::temp_dir().join(format!("sl-dl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unique_path(&dir, "f.zip"), dir.join("f.zip"));
        std::fs::write(dir.join("f.zip"), b"").unwrap();
        assert_eq!(unique_path(&dir, "f.zip"), dir.join("f (1).zip"));
        std::fs::write(dir.join("noext"), b"").unwrap();
        assert_eq!(unique_path(&dir, "noext"), dir.join("noext (1)"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
