//! Widget packages: a folder or a `.slw` file (a zip archive) holding `manifest.json`, the
//! widget files and, for signed packages, `signature.json`.
//!
//! Pipeline: **read** ([`read_slw`] / [`read_folder`], everything in memory with hard limits and
//! path checks, nothing touches the install root) → **verify** ([`UnverifiedPackage::verify`],
//! ed25519 over [`package_digest`]) → **install** ([`install`], staged write + atomic swap under
//! a host-chosen root, then [`sl_core::resolve_under_root`]).
//!
//! ## Signature
//! `signature.json` = `{"version":1,"algorithm":"ed25519","publicKey":b64,"signature":b64}`.
//! The signed message is `b"starlight-widget-signature-v1\0" || digest`, where `digest` =
//! SHA-256 of `"starlight-widget-v1\n"` followed by, for every file except `signature.json`
//! sorted by path (bytewise): `"{path}\n{len}\n{sha256-hex}\n"`. `manifest.json` is one of the
//! files, so the manifest and every byte of every file are covered; adding, removing or
//! renaming a file changes the digest. Verification uses `verify_strict`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{PackageError, Result, invalid};
use crate::manifest::{MANIFEST_FILE, ParsedManifest, is_safe_package_path, is_safe_segment, parse_manifest};

/// Name of the signature file at the package root (excluded from the digest).
pub const SIGNATURE_FILE: &str = "signature.json";
const DIGEST_DOMAIN: &[u8] = b"starlight-widget-v1\n";
const SIGNATURE_DOMAIN: &[u8] = b"starlight-widget-signature-v1\0";

/// Hard limits applied while reading a package (before anything is verified or written).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageLimits {
    /// Maximum number of files (directories not counted).
    pub max_files: usize,
    /// Maximum uncompressed size of one file.
    pub max_file_bytes: u64,
    /// Maximum total uncompressed size.
    pub max_total_bytes: u64,
    /// Maximum size of the `.slw` file itself.
    pub max_archive_bytes: u64,
    /// Maximum uncompressed/compressed ratio for entries larger than 1 MiB (zip bombs).
    pub max_compression_ratio: u64,
    /// Maximum directory depth when reading a folder.
    pub max_depth: usize,
}

impl Default for PackageLimits {
    fn default() -> Self {
        Self {
            max_files: 1000,
            max_file_bytes: 8 * 1024 * 1024,
            max_total_bytes: 32 * 1024 * 1024,
            max_archive_bytes: 32 * 1024 * 1024,
            max_compression_ratio: 100,
            max_depth: 16,
        }
    }
}

/// Which keys the host trusts and whether developer mode is on.
#[derive(Debug, Clone, Default)]
pub struct TrustPolicy {
    /// Unsigned packages are accepted **only** when this is on **and** the source is a folder.
    pub developer_mode: bool,
    /// Raw 32-byte ed25519 public keys allowed to sign packages (gallery / user-pinned keys).
    pub trusted_keys: Vec<[u8; 32]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageSource {
    Folder,
    Slw,
}

/// A package read into memory with all path/size checks done, signature not yet verified.
#[derive(Debug, Clone)]
pub struct UnverifiedPackage {
    pub manifest: ParsedManifest,
    /// Every file (including `manifest.json` and `signature.json` when present), keyed by its
    /// safe relative `/` path.
    pub files: BTreeMap<String, Vec<u8>>,
    pub source: PackageSource,
}

/// A package whose signature (or developer-mode exemption) has been checked.
#[derive(Debug, Clone)]
pub struct VerifiedPackage {
    pub manifest: ParsedManifest,
    pub files: BTreeMap<String, Vec<u8>>,
    /// Public key that signed the package; `None` for an unsigned developer-mode folder.
    pub signer: Option<[u8; 32]>,
    pub digest: [u8; 32],
}

/// Result of [`install`]: what the shell passes to `WidgetPackages::install_in`.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    pub id: String,
    pub version: String,
    pub manifest: Value,
    /// Canonical install directory (`<root>/<id>`), already checked with `resolve_under_root`.
    pub path: PathBuf,
    pub signer: Option<[u8; 32]>,
    pub digest: [u8; 32],
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SignatureFile {
    version: u32,
    algorithm: String,
    public_key: String,
    signature: String,
}

/// Canonical digest over every file except `signature.json` (see module docs).
pub fn package_digest(files: &BTreeMap<String, Vec<u8>>) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(DIGEST_DOMAIN);
    for (path, bytes) in files.iter().filter(|(p, _)| p.as_str() != SIGNATURE_FILE) {
        let file_hash = Sha256::digest(bytes);
        let mut hex = String::with_capacity(64);
        for b in file_hash {
            hex.push_str(&format!("{b:02x}"));
        }
        h.update(format!("{path}\n{}\n{hex}\n", bytes.len()).as_bytes());
    }
    h.finalize().into()
}

fn signed_message(digest: &[u8; 32]) -> Vec<u8> {
    [SIGNATURE_DOMAIN, digest.as_slice()].concat()
}

/// Signs `files` in place: replaces/inserts `signature.json`. Returns the digest.
pub fn sign_package(files: &mut BTreeMap<String, Vec<u8>>, key: &SigningKey) -> [u8; 32] {
    files.remove(SIGNATURE_FILE);
    let digest = package_digest(files);
    let sig = key.sign(&signed_message(&digest));
    let file = SignatureFile {
        version: 1,
        algorithm: "ed25519".into(),
        public_key: B64.encode(key.verifying_key().as_bytes()),
        signature: B64.encode(sig.to_bytes()),
    };
    files.insert(SIGNATURE_FILE.into(), serde_json::to_vec_pretty(&file).expect("serializable"));
    digest
}

impl UnverifiedPackage {
    /// Checks the signature against `trust`.
    /// - `signature.json` present: must parse and verify (`verify_strict`) — even in developer
    ///   mode — and its key must be in `trust.trusted_keys`.
    /// - absent: accepted only for [`PackageSource::Folder`] with `trust.developer_mode`.
    pub fn verify(self, trust: &TrustPolicy) -> Result<VerifiedPackage> {
        let digest = package_digest(&self.files);
        let signer = match self.files.get(SIGNATURE_FILE) {
            None => {
                if !(trust.developer_mode && self.source == PackageSource::Folder) {
                    return Err(PackageError::Unsigned);
                }
                None
            }
            Some(raw) => {
                let bad = |m: &str| PackageError::BadSignature(m.to_owned());
                let sf: SignatureFile = serde_json::from_slice(raw).map_err(|e| bad(&e.to_string()))?;
                if sf.version != 1 || sf.algorithm != "ed25519" {
                    return Err(bad("unsupported signature version/algorithm"));
                }
                let pk: [u8; 32] = B64
                    .decode(sf.public_key.as_bytes())
                    .ok()
                    .and_then(|v| v.try_into().ok())
                    .ok_or_else(|| bad("publicKey must be 32 bytes of base64"))?;
                let sig: [u8; 64] = B64
                    .decode(sf.signature.as_bytes())
                    .ok()
                    .and_then(|v| v.try_into().ok())
                    .ok_or_else(|| bad("signature must be 64 bytes of base64"))?;
                let vk = VerifyingKey::from_bytes(&pk).map_err(|_| bad("invalid public key"))?;
                vk.verify_strict(&signed_message(&digest), &Signature::from_bytes(&sig))
                    .map_err(|_| bad("signature does not match the package contents"))?;
                if !trust.trusted_keys.contains(&pk) {
                    return Err(PackageError::UntrustedSigner);
                }
                Some(pk)
            }
        };
        Ok(VerifiedPackage { manifest: self.manifest, files: self.files, signer, digest })
    }
}

/// Accumulates files while enforcing path rules and limits.
struct Collector {
    limits: PackageLimits,
    files: BTreeMap<String, Vec<u8>>,
    /// Lowercased paths (Windows/macOS file systems are case-insensitive).
    folded: BTreeSet<String>,
    total: u64,
}

impl Collector {
    fn new(limits: PackageLimits) -> Self {
        Self { limits, files: BTreeMap::new(), folded: BTreeSet::new(), total: 0 }
    }

    fn check_path(&self, path: &str) -> Result<()> {
        if !is_safe_package_path(path) {
            return Err(invalid(format!("unsafe path `{}` in package", path.escape_debug())));
        }
        Ok(())
    }

    /// Validates `path` and reads at most `max_file_bytes` (+1 to detect overflow) from `r`.
    fn add(&mut self, path: &str, declared: Option<u64>, r: &mut dyn Read) -> Result<()> {
        self.check_path(path)?;
        let lower = path.to_ascii_lowercase();
        // A file and a directory must not share a name (`a` and `a/b`), case-insensitively.
        let mut prefix = String::new();
        for seg in lower.split('/').take(lower.split('/').count() - 1) {
            prefix.push_str(seg);
            if self.folded.contains(&prefix) {
                return Err(invalid(format!("`{prefix}` is both a file and a directory")));
            }
            prefix.push('/');
        }
        let as_dir = format!("{lower}/");
        if self.folded.range(as_dir.clone()..).next().is_some_and(|k| k.starts_with(&as_dir)) {
            return Err(invalid(format!("`{path}` is both a file and a directory")));
        }
        if !self.folded.insert(lower) {
            return Err(invalid(format!("duplicate path `{path}` (paths are case-insensitive)")));
        }
        if self.files.len() >= self.limits.max_files {
            return Err(PackageError::TooLarge(format!("more than {} files", self.limits.max_files)));
        }
        if declared.is_some_and(|d| d > self.limits.max_file_bytes) {
            return Err(PackageError::TooLarge(format!("`{path}` exceeds {} bytes", self.limits.max_file_bytes)));
        }
        let mut buf = Vec::new();
        r.take(self.limits.max_file_bytes + 1).read_to_end(&mut buf)?;
        let n = buf.len() as u64;
        if n > self.limits.max_file_bytes {
            return Err(PackageError::TooLarge(format!("`{path}` exceeds {} bytes", self.limits.max_file_bytes)));
        }
        if declared.is_some_and(|d| d != n) {
            return Err(invalid(format!("`{path}`: size does not match the archive header")));
        }
        self.total += n;
        if self.total > self.limits.max_total_bytes {
            return Err(PackageError::TooLarge(format!("package exceeds {} bytes", self.limits.max_total_bytes)));
        }
        self.files.insert(path.to_owned(), buf);
        Ok(())
    }

    fn finish(self, source: PackageSource) -> Result<UnverifiedPackage> {
        let raw = self.files.get(MANIFEST_FILE).ok_or_else(|| invalid("missing manifest.json at the package root"))?;
        let value: Value = serde_json::from_slice(raw).map_err(|e| invalid(format!("manifest.json: {e}")))?;
        let manifest = parse_manifest(&value)?;
        for f in manifest.required_files() {
            if !self.files.contains_key(f) {
                return Err(invalid(format!("manifest references missing file `{f}`")));
            }
        }
        Ok(UnverifiedPackage { manifest, files: self.files, source })
    }
}

/// Reads a `.slw` archive into memory. Rejects (before any disk write): archives over
/// `max_archive_bytes`, encrypted entries, symlinks, entry names that are not
/// [`is_safe_package_path`] (zip-slip: `../`, absolute, drive, backslash, ADS, device names),
/// case-insensitive duplicates, sizes that lie about their header, oversized files/totals and
/// suspicious compression ratios.
pub fn read_slw(path: &Path, limits: &PackageLimits) -> Result<UnverifiedPackage> {
    let file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len > limits.max_archive_bytes {
        return Err(PackageError::TooLarge(format!("archive exceeds {} bytes", limits.max_archive_bytes)));
    }
    read_slw_from(file, limits)
}

/// [`read_slw`] over any seekable reader (e.g. bytes downloaded by the gallery).
pub fn read_slw_from<R: Read + std::io::Seek>(reader: R, limits: &PackageLimits) -> Result<UnverifiedPackage> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| invalid(format!("not a valid .slw archive: {e}")))?;
    // +1 for signature.json, + some slack for directory entries.
    if zip.len() > limits.max_files * 2 + 1 {
        return Err(PackageError::TooLarge(format!("more than {} entries", limits.max_files)));
    }
    let mut c = Collector::new(*limits);
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| invalid(format!("entry {i}: {e}")))?;
        let name = entry.name().to_owned();
        if entry.encrypted() {
            return Err(invalid(format!("encrypted entry `{name}`")));
        }
        if entry.is_symlink() || entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(invalid(format!("symlink entry `{name}`")));
        }
        if entry.is_dir() {
            let dir = name.strip_suffix('/').unwrap_or(&name);
            c.check_path(dir)?;
            continue;
        }
        let size = entry.size();
        let packed = entry.compressed_size().max(1);
        if size > 1024 * 1024 && size / packed > limits.max_compression_ratio {
            return Err(PackageError::TooLarge(format!("`{name}` has a suspicious compression ratio")));
        }
        c.add(&name, Some(size), &mut entry)?;
    }
    c.finish(PackageSource::Slw)
}

/// Reads a package folder (developer mode or an already-expanded package) into memory.
/// Symlinks / junctions anywhere inside are rejected; every name must be [`is_safe_segment`].
pub fn read_folder(dir: &Path, limits: &PackageLimits) -> Result<UnverifiedPackage> {
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(invalid("package folder is not a directory"));
    }
    let mut c = Collector::new(*limits);
    let mut stack: Vec<(PathBuf, String, usize)> = vec![(dir.to_path_buf(), String::new(), 0)];
    while let Some((abs, rel, depth)) = stack.pop() {
        if depth > limits.max_depth {
            return Err(invalid("package folder is nested too deeply"));
        }
        let mut entries: Vec<_> = fs::read_dir(&abs)?.collect::<std::io::Result<_>>()?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name();
            let name = name.to_str().ok_or_else(|| invalid("non UTF-8 file name in package"))?;
            if !is_safe_segment(name) {
                return Err(invalid(format!("unsafe file name `{}` in package", name.escape_debug())));
            }
            let child_rel = if rel.is_empty() { name.to_owned() } else { format!("{rel}/{name}") };
            let ft = fs::symlink_metadata(e.path())?.file_type();
            if ft.is_symlink() {
                return Err(invalid(format!("symlink / junction `{child_rel}` in package")));
            }
            if ft.is_dir() {
                stack.push((e.path(), child_rel, depth + 1));
            } else if ft.is_file() {
                let mut f = fs::File::open(e.path())?;
                let len = f.metadata()?.len();
                c.add(&child_rel, Some(len), &mut f)?;
            } else {
                return Err(invalid(format!("`{child_rel}` is not a regular file")));
            }
        }
    }
    c.finish(PackageSource::Folder)
}

/// Writes a verified package to `<root>/<id>` (replacing an older version atomically-ish:
/// staged in `<root>/~staging-…`, old version moved aside, staging renamed, old removed) and
/// returns the canonical path checked with [`sl_core::resolve_under_root`]. `root` must exist
/// and is chosen by the host (e.g. `%LOCALAPPDATA%\Starlight\widgets`), never by the UI or the
/// package. Callers must serialize installs of the same id.
pub fn install(pkg: &VerifiedPackage, root: &Path) -> Result<InstalledPackage> {
    let root = root.canonicalize().map_err(|e| invalid(format!("install root: {e}")))?;
    let id = pkg.manifest.id().to_owned();
    if !is_safe_segment(&id) {
        return Err(invalid(format!("unsafe widget id `{id}`")));
    }
    // `~` is not allowed in package ids, so these names never collide with an installed widget.
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let staging = root.join(format!("~staging-{id}-{}-{nonce}", std::process::id()));
    let trash = root.join(format!("~old-{id}-{}-{nonce}", std::process::id()));
    let result = (|| -> Result<()> {
        fs::create_dir(&staging)?;
        for (rel, bytes) in &pkg.files {
            debug_assert!(is_safe_package_path(rel));
            let mut target = staging.clone();
            for seg in rel.split('/') {
                target.push(seg);
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&target)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        let dest = root.join(&id);
        if fs::symlink_metadata(&dest).is_ok() {
            fs::rename(&dest, &trash)?;
        }
        if let Err(e) = fs::rename(&staging, &dest) {
            let _ = fs::rename(&trash, &dest);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&trash);
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    let dest = root.join(&id);
    let dest_str = dest.to_str().ok_or_else(|| invalid("install path is not valid UTF-8"))?;
    let path = sl_core::resolve_under_root(dest_str, &root)?;
    Ok(InstalledPackage {
        id,
        version: pkg.manifest.manifest.version.clone(),
        manifest: pkg.manifest.raw.clone(),
        path,
        signer: pkg.signer,
        digest: pkg.digest,
    })
}

/// Signer pinning (trust on first use) for an install over an existing package.
///
/// `pinned` is the signer recorded for the installed version: `None` when nothing is installed
/// or it was an unsigned developer-mode folder. Once a package has been installed signed, every
/// upgrade must be signed by **the same key**: another key, or no signature at all, is
/// [`PackageError::SignerMismatch`]. An unsigned (developer) install may be replaced by a signed
/// one, which then becomes the pin. Call it **before** [`install`] (which replaces the files).
pub fn check_signer_pin(pinned: Option<[u8; 32]>, signer: Option<[u8; 32]>) -> Result<()> {
    match pinned {
        Some(k) if signer != Some(k) => Err(PackageError::SignerMismatch),
        _ => Ok(()),
    }
}

/// read_slw → verify → install.
pub fn install_from_slw(slw: &Path, root: &Path, trust: &TrustPolicy, limits: &PackageLimits) -> Result<InstalledPackage> {
    install(&read_slw(slw, limits)?.verify(trust)?, root)
}

/// read_folder → verify (unsigned allowed only with `trust.developer_mode`) → install (copy).
pub fn install_from_folder(
    dir: &Path,
    root: &Path,
    trust: &TrustPolicy,
    limits: &PackageLimits,
) -> Result<InstalledPackage> {
    install(&read_folder(dir, limits)?.verify(trust)?, root)
}

/// Writes `files` as a `.slw` (deflate) archive. Used by tooling and tests.
pub fn write_slw(files: &BTreeMap<String, Vec<u8>>, out: &Path) -> Result<()> {
    let f = fs::File::create(out)?;
    let mut zw = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (path, bytes) in files {
        zw.start_file(path.as_str(), opts).map_err(|e| invalid(e.to_string()))?;
        zw.write_all(bytes)?;
    }
    zw.finish().map_err(|e| invalid(e.to_string()))?;
    Ok(())
}
