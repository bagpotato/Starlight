//! Serialized-engine cache for fast startup.
//!
//! File layout (`engine.bin`):
//! `MAGIC (8) | format version u32 LE | key len u16 LE | key (crate versions) | fingerprint u64 LE | adblock dat`.
//! The cache is discarded when the format version, the sl-adblock / adblock-rust versions or
//! the fingerprint of the source lists change, or when adblock-rust rejects the payload.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::lists::{FilterList, atomic_write, build_engine, fingerprint};

const MAGIC: &[u8; 8] = b"SLADBLK\0";
/// Bump when the cache layout or the way lists are compiled changes.
pub const CACHE_FORMAT_VERSION: u32 = 2;
/// adblock-rust version the cache was produced with (its dat format is not stable across
/// minor versions). Keep in sync with `Cargo.toml`.
pub const ADBLOCK_VERSION: &str = "0.13.6";

fn version_key() -> String {
    format!(
        "sl-adblock {} / adblock {}",
        env!("CARGO_PKG_VERSION"),
        ADBLOCK_VERSION
    )
}

/// Engine cache inside a host-provided folder.
#[derive(Debug, Clone)]
pub struct EngineCache {
    path: PathBuf,
}

impl EngineCache {
    /// Uses `<dir>/engine.bin`.
    pub fn new(dir: impl AsRef<Path>) -> Self {
        Self {
            path: dir.as_ref().join("engine.bin"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the engine atomically, tagged with `fingerprint`.
    pub fn save(&self, engine: &adblock::Engine, fingerprint: u64) -> io::Result<()> {
        let payload = engine.serialize();
        let key = version_key();
        let mut data = Vec::with_capacity(payload.len() + 64);
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&CACHE_FORMAT_VERSION.to_le_bytes());
        data.extend_from_slice(&(key.len() as u16).to_le_bytes());
        data.extend_from_slice(key.as_bytes());
        data.extend_from_slice(&fingerprint.to_le_bytes());
        data.extend_from_slice(&payload);
        atomic_write(&self.path, &data)
    }

    /// Loads the engine if the cache matches `fingerprint` and the current versions.
    /// A stale or corrupt cache file is deleted.
    pub fn load(&self, fingerprint: u64) -> Option<adblock::Engine> {
        let data = fs::read(&self.path).ok()?;
        match parse(&data, fingerprint) {
            Ok(engine) => Some(engine),
            Err(reason) => {
                tracing::debug!(path = %self.path.display(), reason, "discarding adblock engine cache");
                let _ = fs::remove_file(&self.path);
                None
            }
        }
    }

    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

fn parse(data: &[u8], expected_fp: u64) -> Result<adblock::Engine, &'static str> {
    let rest = data.strip_prefix(MAGIC.as_slice()).ok_or("bad magic")?;
    let (ver, rest) = split(rest, 4).ok_or("truncated")?;
    if u32::from_le_bytes(ver.try_into().map_err(|_| "truncated")?) != CACHE_FORMAT_VERSION {
        return Err("format version mismatch");
    }
    let (klen, rest) = split(rest, 2).ok_or("truncated")?;
    let klen = u16::from_le_bytes(klen.try_into().map_err(|_| "truncated")?) as usize;
    let (key, rest) = split(rest, klen).ok_or("truncated")?;
    if key != version_key().as_bytes() {
        return Err("crate version mismatch");
    }
    let (fp, payload) = split(rest, 8).ok_or("truncated")?;
    if u64::from_le_bytes(fp.try_into().map_err(|_| "truncated")?) != expected_fp {
        return Err("lists changed");
    }
    let mut engine = adblock::Engine::default();
    engine
        .deserialize(payload)
        .map_err(|_| "adblock rejected payload")?;
    Ok(engine)
}

fn split(b: &[u8], n: usize) -> Option<(&[u8], &[u8])> {
    (b.len() >= n).then(|| b.split_at(n))
}

/// How [`load_or_build`] obtained the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineOrigin {
    Cache,
    Compiled,
}

/// Returns an engine for `lists`, from the cache when it is fresh, otherwise compiling it
/// and refreshing the cache (cache write errors are logged, not fatal).
pub fn load_or_build(cache: &EngineCache, lists: &[FilterList]) -> (adblock::Engine, EngineOrigin) {
    let fp = fingerprint(lists);
    if let Some(engine) = cache.load(fp) {
        return (engine, EngineOrigin::Cache);
    }
    let engine = build_engine(lists);
    if let Err(e) = cache.save(&engine, fp) {
        tracing::warn!(error = %e, "could not write adblock engine cache");
    }
    (engine, EngineOrigin::Compiled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_rejects_old_format_version() {
        let dir = std::env::temp_dir().join(format!("sl-adblock-ver-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = EngineCache::new(&dir);
        let lists = vec![FilterList::fallback()];
        let fp = fingerprint(&lists);
        let engine = build_engine(&lists);
        cache.save(&engine, fp).unwrap();

        let mut bytes = fs::read(cache.path()).unwrap();
        // Version sits right after the 8-byte magic.
        bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
        fs::write(cache.path(), &bytes).unwrap();

        assert!(cache.load(fp).is_none());
        assert!(!cache.path().exists(), "old version cache must be deleted");
        let _ = fs::remove_dir_all(&dir);
    }
}
