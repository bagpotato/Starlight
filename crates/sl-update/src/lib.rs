//! Starlight self-updater.
//!
//! 1. Fetch the signed feed over HTTPS ([`feed`]) and verify its ed25519
//!    signature with the key embedded at build time from
//!    `installer/keys/update_public.key` ([`UPDATE_PUBLIC_KEY`]).
//! 2. Refuse downgrades, other channels, non-https URLs, absurd sizes.
//! 3. Download to `%LOCALAPPDATA%\Starlight\updates\<v>.partial` with resume and
//!    retries, check size + SHA-256, rename to `<v>.zip` ([`download`]).
//! 4. Unpack side by side into `app-<v>\` and record it as `next` ([`layout`]).
//! 5. On the next launch the launcher stub (`starlight-launcher`, installed as
//!    `Starlight.exe`) switches `current` atomically, keeps `previous`, and
//!    rolls back automatically if the new version fails to start.
//!
//! The WebView2 runtime is **not** updated here (Windows does it); see
//! [`webview2`] for the presence check.

pub mod download;
pub mod feed;
pub mod hex;
pub mod http;
pub mod layout;
pub mod lock;
pub mod version;
pub mod webview2;

#[cfg(test)]
mod build_tests;

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::feed::VerifiedUpdate;
use crate::http::HttpClient;
use crate::layout::InstallLayout;
use crate::version::Version;

include!(concat!(env!("OUT_DIR"), "/update_public_key.rs"));

/// Feed URL; override at build time with `STARLIGHT_UPDATE_FEED_URL`.
pub const DEFAULT_FEED_URL: &str = match option_env!("STARLIGHT_UPDATE_FEED_URL") {
    Some(u) => u,
    None => "https://updates.starlight.invalid/stable/feed.json",
};
pub const DEFAULT_CHANNEL: &str = "stable";

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("feed inválido: {0}")]
    Feed(String),
    #[error("firma del feed no válida")]
    BadSignature,
    #[error("este build no tiene clave pública de actualizaciones")]
    NoPublicKey,
    #[error("el feed ofrece {offered}, anterior a la instalada {installed} (downgrade rechazado)")]
    Downgrade { offered: String, installed: String },
    #[error("tamaño incorrecto: se esperaban {expected} bytes, hay {got}")]
    SizeMismatch { expected: u64, got: u64 },
    #[error("el SHA-256 del paquete no coincide con el feed firmado")]
    HashMismatch,
    #[error("red: {0}")]
    Network(String),
    #[error("instalación: {0}")]
    Stage(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    /// The version was rolled back before; it is not offered again.
    Blocked(Version),
    /// Unpacked and recorded as `next`; applied on next launch.
    Staged(Version),
}

/// `%LOCALAPPDATA%\Starlight\updates`.
pub fn default_download_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Starlight").join("updates"))
}

pub struct Updater<'a> {
    pub http: &'a dyn HttpClient,
    pub public_key: [u8; 32],
    pub feed_url: String,
    pub channel: String,
    pub layout: InstallLayout,
    pub download_dir: PathBuf,
    pub attempts: u32,
}

impl<'a> Updater<'a> {
    pub fn new(http: &'a dyn HttpClient, install_root: &Path, download_dir: PathBuf) -> Self {
        Self {
            http,
            public_key: UPDATE_PUBLIC_KEY,
            feed_url: DEFAULT_FEED_URL.to_owned(),
            channel: DEFAULT_CHANNEL.to_owned(),
            layout: InstallLayout::new(install_root),
            download_dir,
            attempts: download::DEFAULT_ATTEMPTS,
        }
    }

    /// Fetches and verifies the feed; `Ok(None)` if nothing newer.
    pub fn check(&self, current: &Version) -> Result<Option<VerifiedUpdate>, UpdateError> {
        if !feed::is_https_url(&self.feed_url) {
            return Err(UpdateError::Feed(
                "la URL del feed debe ser https://".into(),
            ));
        }
        let resp = self
            .http
            .get(&self.feed_url, 0)
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        if resp.status != 200 {
            return Err(UpdateError::Network(format!("feed: HTTP {}", resp.status)));
        }
        let mut bytes = Vec::new();
        resp.body
            .take(feed::MAX_FEED_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        let feed = feed::verify(&bytes, &self.public_key)?;
        feed.check(current, &self.channel)
    }

    /// Full background cycle: check → download → verify → stage → prune.
    pub fn run(&self) -> Result<Outcome, UpdateError> {
        let current = self.layout.current().ok_or_else(|| {
            UpdateError::Stage("no hay versión actual (instalación sin puntero current)".into())
        })?;
        let Some(update) = self.check(&current)? else {
            return Ok(Outcome::UpToDate);
        };
        if self.layout.blocked().as_ref() == Some(&update.version) {
            return Ok(Outcome::Blocked(update.version));
        }
        if self.layout.next().as_ref() == Some(&update.version) {
            return Ok(Outcome::Staged(update.version));
        }
        let pkg = download::download(self.http, &update, &self.download_dir, self.attempts)?;
        self.layout.stage_zip(&pkg, &update.version)?;
        let _ = std::fs::remove_file(&pkg);
        self.layout.prune();
        Ok(Outcome::Staged(update.version))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{HttpError, HttpResponse};
    use sha2::Digest;
    use std::collections::HashMap;
    use std::io::Cursor;

    struct MapHttp(HashMap<String, Vec<u8>>);
    impl HttpClient for MapHttp {
        fn get(&self, url: &str, from: u64) -> Result<HttpResponse, HttpError> {
            let d = self
                .0
                .get(url)
                .ok_or_else(|| HttpError::Transport("404".into()))?;
            let (status, start) = if from > 0 {
                (206, from as usize)
            } else {
                (200, 0)
            };
            Ok(HttpResponse {
                status,
                content_range: (status == 206)
                    .then(|| format!("bytes {start}-{}/{}", d.len() - 1, d.len())),
                body: Box::new(Cursor::new(d[start..].to_vec())),
            })
        }
    }

    fn setup(
        pkg_bytes: Vec<u8>,
        feed_version: &str,
        signed_sha_of: &[u8],
    ) -> (tempfile::TempDir, MapHttp, [u8; 32]) {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app-0.1.0");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join(layout::APP_EXE), b"old").unwrap();
        std::fs::write(root.path().join("current"), "0.1.0").unwrap();

        let key = feed::tests::key();
        let mut f = feed::tests::feed(feed_version);
        f.url = "https://cdn.example/p.zip".into();
        f.sha256 = hex::encode(&sha2::Sha256::digest(signed_sha_of));
        f.size = signed_sha_of.len() as u64;
        let signed = serde_json::to_vec(&feed::sign(&f, &key).unwrap()).unwrap();
        let http = MapHttp(HashMap::from([
            ("https://cdn.example/feed.json".to_owned(), signed),
            ("https://cdn.example/p.zip".to_owned(), pkg_bytes),
        ]));
        (root, http, key.verifying_key().to_bytes())
    }

    fn updater<'a>(http: &'a MapHttp, root: &Path, pk: [u8; 32]) -> Updater<'a> {
        let mut u = Updater::new(http, root, root.join("dl"));
        u.public_key = pk;
        u.feed_url = "https://cdn.example/feed.json".into();
        u
    }

    fn package() -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("p.zip");
        layout::tests::make_zip(
            &p,
            &[("starlight.exe", b"new"), ("ui/dist/base.html", b"<html>")],
        );
        std::fs::read(p).unwrap()
    }

    #[test]
    fn end_to_end_stage_then_switch_on_launch() {
        let pkg = package();
        let (root, http, pk) = setup(pkg.clone(), "0.2.0", &pkg);
        let u = updater(&http, root.path(), pk);
        assert_eq!(
            u.run().unwrap(),
            Outcome::Staged(Version::parse("0.2.0").unwrap())
        );
        assert_eq!(u.layout.current().unwrap().to_string(), "0.1.0");
        let sw = u.layout.apply_pending().unwrap().unwrap();
        assert_eq!(sw.to.to_string(), "0.2.0");
        assert_eq!(std::fs::read(u.layout.app_exe(&sw.to)).unwrap(), b"new");
        // Now up to date.
        assert_eq!(u.run().unwrap(), Outcome::UpToDate);
    }

    #[test]
    fn package_not_matching_signed_hash_is_never_staged() {
        let pkg = package();
        let mut evil = pkg.clone();
        let n = evil.len();
        evil[n / 2] ^= 1;
        let (root, http, pk) = setup(evil, "0.2.0", &pkg);
        let u = updater(&http, root.path(), pk);
        assert!(matches!(u.run(), Err(UpdateError::HashMismatch)));
        assert_eq!(u.layout.next(), None);
        assert!(!root.path().join("app-0.2.0").exists());
    }

    #[test]
    fn downgrade_feed_is_refused() {
        let pkg = package();
        let (root, http, pk) = setup(pkg.clone(), "0.0.9", &pkg);
        let u = updater(&http, root.path(), pk);
        assert!(matches!(u.run(), Err(UpdateError::Downgrade { .. })));
    }

    #[test]
    fn wrong_key_feed_is_refused() {
        let pkg = package();
        let (root, http, _) = setup(pkg.clone(), "0.2.0", &pkg);
        let other = ed25519_dalek::SigningKey::from_bytes(&[1; 32])
            .verifying_key()
            .to_bytes();
        let u = updater(&http, root.path(), other);
        assert!(matches!(u.run(), Err(UpdateError::BadSignature)));
    }

    #[test]
    fn rolled_back_version_is_not_restaged() {
        let pkg = package();
        let (root, http, pk) = setup(pkg.clone(), "0.2.0", &pkg);
        std::fs::write(root.path().join("blocked"), "0.2.0").unwrap();
        let u = updater(&http, root.path(), pk);
        assert!(matches!(u.run().unwrap(), Outcome::Blocked(_)));
    }
}
