//! Filter lists: sources, the built-in fallback list and the on-disk list store.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Text of the built-in fallback list (works offline on first run).
pub const FALLBACK_LIST: &str = include_str!("fallback.txt");
/// Id of the built-in list.
pub const FALLBACK_ID: &str = "starlight-fallback";

/// A filter list's id and full text, ready to be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterList {
    pub id: String,
    pub text: String,
}

impl FilterList {
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
        }
    }

    /// The built-in fallback list.
    pub fn fallback() -> Self {
        Self::new(FALLBACK_ID, FALLBACK_LIST)
    }
}

/// Where a list is downloaded from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListSource {
    /// Stable id, also the file name in the store (`[a-z0-9-]`).
    pub id: String,
    /// HTTPS URL of the list.
    pub url: String,
    /// Minimum number of rules a download must contain to be accepted.
    pub min_rules: usize,
}

impl ListSource {
    pub fn new(id: impl Into<String>, url: impl Into<String>, min_rules: usize) -> Self {
        Self {
            id: id.into(),
            url: url.into(),
            min_rules,
        }
    }

    /// EasyList (ads). Official URL from <https://easylist.to/>.
    pub fn easylist() -> Self {
        Self::new(
            "easylist",
            "https://easylist.to/easylist/easylist.txt",
            1_000,
        )
    }

    /// EasyPrivacy (trackers). Official URL from <https://easylist.to/>.
    pub fn easyprivacy() -> Self {
        Self::new(
            "easyprivacy",
            "https://easylist.to/easylist/easyprivacy.txt",
            1_000,
        )
    }

    /// EasyList Spanish (optional regional list).
    pub fn easylist_spanish() -> Self {
        Self::new(
            "easylist-spanish",
            "https://easylist-downloads.adblockplus.org/easylistspanish.txt",
            100,
        )
    }

    /// Default set: EasyList + EasyPrivacy, plus the Spanish list if requested.
    pub fn defaults(include_spanish: bool) -> Vec<Self> {
        let mut v = vec![Self::easylist(), Self::easyprivacy()];
        if include_spanish {
            v.push(Self::easylist_spanish());
        }
        v
    }
}

/// Metadata stored next to a downloaded list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListMeta {
    pub url: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Unix seconds of the last successful check (200 or 304).
    pub checked_at: u64,
    /// Number of rule lines in the stored text.
    pub rules: usize,
    pub bytes: usize,
    /// Hex FNV-1a 64 of the stored text.
    pub hash: String,
    /// `! Expires:` interval of the list, in seconds.
    pub expires_secs: Option<u64>,
}

/// Directory with one `<id>.list` file per downloaded list. Each file is a single JSON
/// metadata line followed by the list text, so text and metadata are replaced together
/// in one atomic rename.
#[derive(Debug, Clone)]
pub struct ListStore {
    dir: PathBuf,
}

impl ListStore {
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, id: &str) -> io::Result<PathBuf> {
        let valid = !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if !valid {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid list id {id:?}"),
            ));
        }
        Ok(self.dir.join(format!("{id}.list")))
    }

    /// Reads a stored list (metadata + text). `None` if absent or unreadable.
    pub fn load(&self, id: &str) -> Option<(ListMeta, String)> {
        let raw = fs::read_to_string(self.path_for(id).ok()?).ok()?;
        let (meta_line, text) = raw.split_once('\n')?;
        let meta: ListMeta = serde_json::from_str(meta_line).ok()?;
        Some((meta, text.to_string()))
    }

    pub fn meta(&self, id: &str) -> Option<ListMeta> {
        self.load(id).map(|(m, _)| m)
    }

    /// Atomically writes (replaces) a list.
    pub fn save(&self, id: &str, meta: &ListMeta, text: &str) -> io::Result<()> {
        let path = self.path_for(id)?;
        let meta_line = serde_json::to_string(meta).map_err(io::Error::other)?;
        let mut data = Vec::with_capacity(meta_line.len() + 1 + text.len());
        data.extend_from_slice(meta_line.as_bytes());
        data.push(b'\n');
        data.extend_from_slice(text.as_bytes());
        atomic_write(&path, &data)
    }

    /// Updates only the metadata (e.g. after a 304), keeping the text.
    pub fn touch(&self, id: &str, meta: &ListMeta) -> io::Result<()> {
        let (_, text) = self
            .load(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "list not stored"))?;
        self.save(id, meta, &text)
    }

    /// Lists to compile for `sources`: the built-in fallback first, then every source
    /// that has been downloaded. Missing sources are skipped.
    pub fn filter_lists(&self, sources: &[ListSource]) -> Vec<FilterList> {
        let mut lists = vec![FilterList::fallback()];
        for s in sources {
            if let Some((_, text)) = self.load(&s.id) {
                lists.push(FilterList::new(s.id.clone(), text));
            }
        }
        lists
    }
}

/// Writes `data` to a sibling temp file, flushes it and renames it over `path`.
/// `std::fs::rename` replaces the destination on Windows (`MOVEFILE_REPLACE_EXISTING`).
pub(crate) fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    // PID + a per-process counter: two threads writing the same file never share a temp.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
    let result = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Number of rule lines (non-empty, not `!` comments, not `[Adblock ...]` headers).
pub fn count_rules(text: &str) -> usize {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('['))
        .count()
}

/// FNV-1a 64-bit hash: stable across Rust versions (unlike `DefaultHasher`).
pub(crate) fn fnv1a(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub(crate) const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

pub(crate) fn hash_hex(text: &str) -> String {
    format!("{:016x}", fnv1a(FNV_OFFSET, text.as_bytes()))
}

/// Stable fingerprint of a set of lists (ids, order and contents).
pub fn fingerprint(lists: &[FilterList]) -> u64 {
    let mut h = FNV_OFFSET;
    for l in lists {
        h = fnv1a(h, l.id.as_bytes());
        h = fnv1a(h, &[0]);
        h = fnv1a(h, &(l.text.len() as u64).to_le_bytes());
        h = fnv1a(h, l.text.as_bytes());
    }
    h
}

/// Compiles lists into an adblock engine (CPU-heavy for full EasyList: run it off the UI
/// thread, e.g. in `spawn_blocking`).
pub fn build_engine(lists: &[FilterList]) -> adblock::Engine {
    let mut set = adblock::FilterSet::new(false);
    for l in lists {
        set.add_filter_list(l.text.clone(), adblock::lists::ParseOptions::default());
    }
    adblock::Engine::new_with_filter_set(set)
}

/// `! Expires:` of a list, in seconds.
pub(crate) fn expires_secs(text: &str) -> Option<u64> {
    use adblock::lists::ExpiresInterval;
    match adblock::lists::read_list_metadata(text).expires? {
        ExpiresInterval::Hours(h) => Some(u64::from(h) * 3600),
        ExpiresInterval::Days(d) => Some(u64::from(d) * 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_is_safe_across_threads() {
        let dir = std::env::temp_dir().join(format!("sl-adblock-aw-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("list.txt");
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let data = format!("writer {i} ").repeat(4096);
                    for _ in 0..10 {
                        // A rename can lose a race on Windows (sharing violation); what
                        // matters is that the file is never torn by a shared temp file.
                        let _ = atomic_write(&path, data.as_bytes());
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let text = fs::read_to_string(&path).unwrap();
        let first = text.split(' ').take(2).collect::<Vec<_>>().join(" ");
        assert_eq!(text, format!("{first} ").repeat(4096), "torn write");
        let leftovers = fs::read_dir(&dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .is_ok_and(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            })
            .count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
