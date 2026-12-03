//! Verified, resumable download.
//!
//! Bytes go to `<dir>/<version>.partial`. On a dropped connection the next
//! attempt resumes with `Range` from the partial length (or restarts if the
//! server answers 200). The file is never allowed to exceed the signed size;
//! once complete its SHA-256 must match the signed hash or it is deleted. Only
//! then is it renamed to `<version>.zip`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::UpdateError;
use crate::feed::VerifiedUpdate;
use crate::http::HttpClient;

pub const DEFAULT_ATTEMPTS: u32 = 5;

pub fn download(
    http: &dyn HttpClient,
    update: &VerifiedUpdate,
    dir: &Path,
    attempts: u32,
) -> Result<PathBuf, UpdateError> {
    fs::create_dir_all(dir)?;
    let name = update.version.to_string();
    let partial = dir.join(format!("{name}.partial"));
    let done = dir.join(format!("{name}.zip"));

    // A previously completed, verified download is reused.
    if done.exists() {
        if verify_file(&done, update).is_ok() {
            return Ok(done);
        }
        fs::remove_file(&done)?;
    }

    let mut last_err = None;
    for attempt in 0..attempts.max(1) {
        match fetch_once(http, update, &partial) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(e @ UpdateError::SizeMismatch { .. }) => {
                let _ = fs::remove_file(&partial);
                return Err(e);
            }
            Err(e) => {
                tracing::warn!(attempt, "descarga interrumpida: {e}");
                last_err = Some(e);
            }
        }
    }
    if let Some(e) = last_err {
        return Err(e);
    }
    if let Err(e) = verify_file(&partial, update) {
        let _ = fs::remove_file(&partial);
        return Err(e);
    }
    fs::rename(&partial, &done)?;
    Ok(done)
}

fn fetch_once(
    http: &dyn HttpClient,
    update: &VerifiedUpdate,
    partial: &Path,
) -> Result<(), UpdateError> {
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(partial)?;
    let mut have = file.metadata()?.len();
    if have > update.size {
        file.set_len(0)?;
        have = 0;
    }
    if have == update.size {
        return Ok(());
    }
    let resp = http
        .get(&update.url, have)
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    let offset = match resp.status {
        206 if have > 0 => {
            if !range_matches(resp.content_range.as_deref(), have, update.size) {
                // A 206 for some other range would splice wrong bytes into the
                // partial: discard it and restart from zero next attempt.
                file.set_len(0)?;
                return Err(UpdateError::Network(format!(
                    "206 con Content-Range inesperado: {:?}",
                    resp.content_range
                )));
            }
            have
        }
        200 => 0,
        416 => {
            // Range not satisfiable: our partial is bogus; restart next attempt.
            file.set_len(0)?;
            return Err(UpdateError::Network("416 Range Not Satisfiable".into()));
        }
        s => return Err(UpdateError::Network(format!("HTTP {s}"))),
    };
    file.set_len(offset)?;
    file.seek(SeekFrom::Start(offset))?;

    let remaining = update.size - offset;
    // Read one byte past the limit to detect an oversized body.
    let mut body = resp.body.take(remaining + 1);
    let mut buf = vec![0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let n = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                file.flush()?;
                return Err(UpdateError::Network(e.to_string()));
            }
        };
        if written + n as u64 > remaining {
            return Err(UpdateError::SizeMismatch {
                expected: update.size,
                got: offset + written + n as u64,
            });
        }
        file.write_all(&buf[..n])?;
        written += n as u64;
    }
    file.flush()?;
    if offset + written != update.size {
        return Err(UpdateError::Network(format!(
            "cuerpo truncado: {} de {} bytes",
            offset + written,
            update.size
        )));
    }
    file.sync_all()?;
    Ok(())
}

/// `Content-Range: bytes <start>-<end>/<total|*>` must start exactly at
/// `from`, end inside the signed size and (if given) report the signed total.
pub fn range_matches(header: Option<&str>, from: u64, size: u64) -> bool {
    let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes ")) else {
        return false;
    };
    let Some((range, total)) = spec.split_once('/') else {
        return false;
    };
    let Some((start, end)) = range.split_once('-') else {
        return false;
    };
    let num = |s: &str| {
        let s = s.trim();
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u64>().ok())
            .flatten()
    };
    let (Some(start), Some(end)) = (num(start), num(end)) else {
        return false;
    };
    let total_ok = total.trim() == "*" || num(total) == Some(size);
    start == from && end >= start && end < size && total_ok
}

pub fn verify_file(path: &Path, update: &VerifiedUpdate) -> Result<(), UpdateError> {
    let len = fs::metadata(path)?.len();
    if len != update.size {
        return Err(UpdateError::SizeMismatch {
            expected: update.size,
            got: len,
        });
    }
    if sha256_file(path)? != update.sha256 {
        return Err(UpdateError::HashMismatch);
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h)?;
    Ok(h.finalize().into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::http::{HttpError, HttpResponse};
    use crate::version::Version;
    use std::cell::RefCell;
    use std::io::Cursor;

    /// Serves `data`; each scripted step decides how a request behaves.
    pub(crate) struct FakeHttp {
        pub data: Vec<u8>,
        pub script: RefCell<Vec<Step>>,
        pub requests: RefCell<Vec<u64>>,
        pub honor_range: bool,
        /// Answer 206 with a Content-Range that does not match the request.
        pub bad_range: bool,
    }

    #[derive(Clone, Copy)]
    pub(crate) enum Step {
        /// Send the body normally.
        Ok,
        /// Send `n` bytes and then fail with a connection reset.
        CutAfter(usize),
        /// Connection refused.
        Refuse,
    }

    struct Failing {
        inner: Cursor<Vec<u8>>,
    }
    impl Read for Failing {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            match self.inner.read(b)? {
                0 => Err(io::Error::new(io::ErrorKind::ConnectionReset, "reset")),
                n => Ok(n),
            }
        }
    }

    impl FakeHttp {
        pub(crate) fn new(data: Vec<u8>, script: Vec<Step>) -> Self {
            Self {
                data,
                script: RefCell::new(script),
                requests: RefCell::new(vec![]),
                honor_range: true,
                bad_range: false,
            }
        }
    }

    impl HttpClient for FakeHttp {
        fn get(&self, _url: &str, from: u64) -> Result<HttpResponse, HttpError> {
            self.requests.borrow_mut().push(from);
            let step = {
                let mut s = self.script.borrow_mut();
                if s.is_empty() { Step::Ok } else { s.remove(0) }
            };
            let (status, start) = if from > 0 && self.honor_range {
                (206, from as usize)
            } else {
                (200, 0)
            };
            let body = self.data[start.min(self.data.len())..].to_vec();
            let len = self.data.len();
            let content_range = (status == 206).then(|| {
                let s = if self.bad_range { start + 1 } else { start };
                format!("bytes {s}-{}/{len}", len - 1)
            });
            match step {
                Step::Refuse => Err(HttpError::Transport("refused".into())),
                Step::Ok => Ok(HttpResponse {
                    status,
                    content_range: content_range.clone(),
                    body: Box::new(Cursor::new(body)),
                }),
                Step::CutAfter(n) => {
                    let cut = body[..n.min(body.len())].to_vec();
                    Ok(HttpResponse {
                        status,
                        content_range,
                        body: Box::new(Failing {
                            inner: Cursor::new(cut),
                        }),
                    })
                }
            }
        }
    }

    pub(crate) fn update_for(data: &[u8]) -> VerifiedUpdate {
        VerifiedUpdate {
            version: Version::parse("0.2.0").unwrap(),
            url: "https://updates.example/p.zip".into(),
            sha256: Sha256::digest(data).into(),
            size: data.len() as u64,
            notes: None,
        }
    }

    fn payload() -> Vec<u8> {
        (0..300_000u32).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn plain_download_verifies_and_renames() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        let http = FakeHttp::new(data.clone(), vec![]);
        let p = download(&http, &update_for(&data), dir.path(), 3).unwrap();
        assert_eq!(fs::read(&p).unwrap(), data);
        assert!(p.ends_with("0.2.0.zip"));
        assert!(!dir.path().join("0.2.0.partial").exists());
    }

    #[test]
    fn interrupted_download_resumes_with_range() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        let http = FakeHttp::new(
            data.clone(),
            vec![Step::CutAfter(100_000), Step::Refuse, Step::Ok],
        );
        let p = download(&http, &update_for(&data), dir.path(), 5).unwrap();
        assert_eq!(fs::read(&p).unwrap(), data);
        assert_eq!(*http.requests.borrow(), vec![0, 100_000, 100_000]);
    }

    #[test]
    fn server_ignoring_range_restarts_from_zero() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        let mut http = FakeHttp::new(data.clone(), vec![Step::CutAfter(50_000), Step::Ok]);
        http.honor_range = false;
        let p = download(&http, &update_for(&data), dir.path(), 5).unwrap();
        assert_eq!(fs::read(&p).unwrap(), data);
    }

    #[test]
    fn partial_from_previous_run_is_resumed() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        fs::write(dir.path().join("0.2.0.partial"), &data[..12_345]).unwrap();
        let http = FakeHttp::new(data.clone(), vec![]);
        download(&http, &update_for(&data), dir.path(), 1).unwrap();
        assert_eq!(*http.requests.borrow(), vec![12_345]);
    }

    #[test]
    fn retries_exhausted_keeps_partial_for_later() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        let http = FakeHttp::new(
            data.clone(),
            vec![Step::CutAfter(10), Step::Refuse, Step::Refuse],
        );
        assert!(matches!(
            download(&http, &update_for(&data), dir.path(), 3),
            Err(UpdateError::Network(_))
        ));
        assert_eq!(
            fs::metadata(dir.path().join("0.2.0.partial"))
                .unwrap()
                .len(),
            10
        );
    }

    #[test]
    fn wrong_hash_is_rejected_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        let mut evil = data.clone();
        evil[1000] ^= 0xff;
        let http = FakeHttp::new(evil, vec![]);
        assert!(matches!(
            download(&http, &update_for(&data), dir.path(), 2),
            Err(UpdateError::HashMismatch)
        ));
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[test]
    fn content_range_is_validated() {
        assert!(range_matches(Some("bytes 10-99/100"), 10, 100));
        assert!(range_matches(Some("bytes 10-99/*"), 10, 100));
        assert!(!range_matches(None, 10, 100));
        assert!(!range_matches(Some("bytes 11-99/100"), 10, 100));
        assert!(!range_matches(Some("bytes 10-100/101"), 10, 100));
        assert!(!range_matches(Some("bytes 10-99/200"), 10, 100));
        assert!(!range_matches(Some("bytes 10-5/100"), 10, 100));
        assert!(!range_matches(Some("bytes +10-99/100"), 10, 100));
        assert!(!range_matches(Some("items 10-99/100"), 10, 100));
    }

    #[test]
    fn mismatched_206_restarts_from_zero() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        fs::write(dir.path().join("0.2.0.partial"), &data[..1000]).unwrap();
        let mut http = FakeHttp::new(data.clone(), vec![]);
        http.bad_range = true;
        let p = download(&http, &update_for(&data), dir.path(), 3).unwrap();
        assert_eq!(fs::read(&p).unwrap(), data);
        // Resume refused (bad range), then a clean download from byte 0.
        assert_eq!(*http.requests.borrow(), vec![1000, 0]);
    }

    #[test]
    fn oversized_body_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let data = payload();
        let mut big = data.clone();
        big.extend_from_slice(b"extra");
        let http = FakeHttp::new(big, vec![]);
        assert!(matches!(
            download(&http, &update_for(&data), dir.path(), 2),
            Err(UpdateError::SizeMismatch { .. })
        ));
        assert!(!dir.path().join("0.2.0.partial").exists());
    }
}
