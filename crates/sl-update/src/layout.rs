//! Side-by-side install layout and the atomic `current` switch.
//!
//! ```text
//! %LOCALAPPDATA%\Programs\Starlight\
//!   Starlight.exe        launcher stub (stable path: shortcuts, registry, Jump List)
//!   current              "0.2.0"  ← the version the launcher starts
//!   previous             "0.1.0"  ← kept for rollback
//!   next                 "0.3.0"  ← staged by the updater, applied on next launch
//!   app-0.1.0\starlight.exe + ui\dist\…
//!   app-0.2.0\…
//! ```
//! Pointer files hold only a validated version string and are replaced with
//! write-temp + `rename` (`MoveFileExW(MOVEFILE_REPLACE_EXISTING)`), so a crash
//! leaves either the old or the new pointer, never a torn one. Nothing inside a
//! running `app-*` folder is ever modified.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use crate::UpdateError;
use crate::lock::{self, LayoutLock};
use crate::version::Version;

pub const APP_EXE: &str = "starlight.exe";
pub const LAUNCHER_EXE: &str = "Starlight.exe";
const MAX_ENTRIES: usize = 20_000;
const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
/// Prefix of the unpack folder. Deliberately not `app-`: neither `prune` nor
/// `launch_target` may ever treat a half-extracted package as a version.
const STAGING_PREFIX: &str = "staging-app-";

#[derive(Debug, Clone)]
pub struct InstallLayout {
    root: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Switched {
    pub from: Option<Version>,
    pub to: Version,
}

impl InstallLayout {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn app_dir(&self, v: &Version) -> PathBuf {
        self.root.join(format!("app-{v}"))
    }

    pub fn app_exe(&self, v: &Version) -> PathBuf {
        self.app_dir(v).join(APP_EXE)
    }

    fn pointer(&self, name: &str) -> Option<Version> {
        let s = fs::read_to_string(self.root.join(name)).ok()?;
        Version::parse(&s)
    }

    pub fn current(&self) -> Option<Version> {
        self.pointer("current")
    }
    pub fn previous(&self) -> Option<Version> {
        self.pointer("previous")
    }
    pub fn next(&self) -> Option<Version> {
        self.pointer("next")
    }

    fn set_pointer(&self, name: &str, v: Option<&Version>) -> io::Result<()> {
        let path = self.root.join(name);
        match v {
            Some(v) => write_atomic(&path, v.to_string().as_bytes()),
            None => match fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }

    fn is_valid_app(&self, v: &Version) -> bool {
        self.app_exe(v).is_file()
    }

    /// Cross-process lock serializing every mutation of the layout.
    fn lock(&self) -> Result<LayoutLock, UpdateError> {
        LayoutLock::acquire(&self.root, lock::DEFAULT_WAIT)
    }

    /// `prune` is best effort: it waits briefly and skips if the layout is busy.
    const PRUNE_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

    /// Unpacks a verified update package into `app-<v>\` (via a staging folder
    /// renamed into place) and records it as `next`.
    pub fn stage_zip(&self, zip_path: &Path, v: &Version) -> Result<(), UpdateError> {
        let _guard = self.lock()?;
        if self.current().as_ref() == Some(v) {
            return Err(UpdateError::Stage(format!("{v} ya es la versión actual")));
        }
        let target = self.app_dir(v);
        let staging = self.root.join(format!("{STAGING_PREFIX}{v}"));
        if staging.exists() {
            fs::remove_dir_all(&staging)?;
        }
        fs::create_dir_all(&staging)?;
        if let Err(e) = extract(zip_path, &staging) {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
        if !staging.join(APP_EXE).is_file() {
            let _ = fs::remove_dir_all(&staging);
            return Err(UpdateError::Stage(format!(
                "el paquete no contiene {APP_EXE}"
            )));
        }
        if target.exists() && self.previous().as_ref() != Some(v) {
            fs::remove_dir_all(&target)?;
        } else if target.exists() {
            // Never delete the rollback copy; keep the freshly unpacked one aside.
            let _ = fs::remove_dir_all(&staging);
            self.set_pointer("next", Some(v))?;
            return Ok(());
        }
        fs::rename(&staging, &target)?;
        self.set_pointer("next", Some(v))?;
        Ok(())
    }

    /// Called by the launcher before starting the app: promotes `next` to
    /// `current`, keeping the old `current` as `previous`.
    pub fn apply_pending(&self) -> Result<Option<Switched>, UpdateError> {
        let _guard = self.lock()?;
        let Some(next) = self.next() else {
            let _ = self.set_pointer("next", None);
            return Ok(None);
        };
        let cur = self.current();
        if cur.as_ref() == Some(&next) || !self.is_valid_app(&next) {
            self.set_pointer("next", None)?;
            return Ok(None);
        }
        if let Some(c) = &cur {
            self.set_pointer("previous", Some(c))?;
        }
        self.set_pointer("current", Some(&next))?; // ← the atomic switch
        self.set_pointer("next", None)?;
        Ok(Some(Switched {
            from: cur,
            to: next,
        }))
    }

    /// Points `current` back at `previous`. The rolled-back version is
    /// remembered in `blocked` so the updater does not re-stage it.
    pub fn rollback(&self) -> Result<Version, UpdateError> {
        let _guard = self.lock()?;
        let prev = self
            .previous()
            .ok_or_else(|| UpdateError::Stage("no hay versión anterior".into()))?;
        if !self.is_valid_app(&prev) {
            return Err(UpdateError::Stage(format!("app-{prev} no está completa")));
        }
        let bad = self.current();
        self.set_pointer("current", Some(&prev))?;
        self.set_pointer("previous", None)?;
        self.set_pointer("next", None)?;
        if let Some(b) = bad {
            self.set_pointer("blocked", Some(&b))?;
        }
        Ok(prev)
    }

    pub fn blocked(&self) -> Option<Version> {
        self.pointer("blocked")
    }

    /// Deletes `app-*` folders that are not current/previous/next, and stale
    /// `staging-app-*` leftovers of a crashed stage. Runs under the layout
    /// lock, so it never races a `stage_zip` in another process. Best effort
    /// (a folder still in use just stays until the next prune; if the lock is
    /// busy nothing is deleted).
    pub fn prune(&self) {
        let Ok(_guard) = LayoutLock::acquire(&self.root, Self::PRUNE_WAIT) else {
            tracing::debug!("prune omitido: la instalación está bloqueada");
            return;
        };
        let keep: Vec<String> = [self.current(), self.previous(), self.next()]
            .into_iter()
            .flatten()
            .map(|v| format!("app-{v}"))
            .collect();
        let Ok(rd) = fs::read_dir(&self.root) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let stale = (name.starts_with("app-") && !keep.contains(&name))
                || name.starts_with(STAGING_PREFIX);
            if stale
                && e.path().is_dir()
                && let Err(err) = fs::remove_dir_all(e.path())
            {
                tracing::debug!("no se pudo borrar {name}: {err}");
            }
        }
    }

    /// Exe the launcher should start: `current`, else the newest valid
    /// `app-*` (first launch after a manual copy).
    pub fn launch_target(&self) -> Option<(Version, PathBuf)> {
        if let Some(v) = self.current()
            && self.is_valid_app(&v)
        {
            let exe = self.app_exe(&v);
            return Some((v, exe));
        }
        let mut best: Option<Version> = None;
        for e in fs::read_dir(&self.root).ok()?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(v) = name.strip_prefix("app-").and_then(Version::parse)
                && self.is_valid_app(&v)
                && best.as_ref().is_none_or(|b| v > *b)
            {
                best = Some(v);
            }
        }
        best.map(|v| {
            let exe = self.app_exe(&v);
            (v, exe)
        })
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Extracts with zip-slip protection (relative, normal components only, no
/// drive/ADS colons), entry-count and total-size limits.
fn extract(zip_path: &Path, dest: &Path) -> Result<(), UpdateError> {
    let bad = |m: String| UpdateError::Stage(m);
    let mut z = zip::ZipArchive::new(File::open(zip_path)?).map_err(|e| bad(e.to_string()))?;
    if z.len() > MAX_ENTRIES {
        return Err(bad("demasiadas entradas".into()));
    }
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| bad(e.to_string()))?;
        let name = entry.name().replace('\\', "/");
        let rel = Path::new(&name);
        let safe = !name.is_empty()
            && !name.contains(':')
            && rel.components().all(|c| matches!(c, Component::Normal(_)));
        if !safe {
            return Err(bad(format!("ruta no permitida en el paquete: {name}")));
        }
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(p) = out.parent() {
            fs::create_dir_all(p)?;
        }
        let mut f = File::create(&out)?;
        let mut limited = (&mut entry).take(MAX_UNPACKED - total + 1);
        let n = io::copy(&mut limited, &mut f)?;
        total += n;
        if total > MAX_UNPACKED {
            return Err(bad("paquete descomprimido demasiado grande".into()));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    pub(crate) fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in files {
            w.start_file(*name, SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn install(l: &InstallLayout, ver: &str) {
        let d = l.app_dir(&v(ver));
        fs::create_dir_all(d.join("ui/dist")).unwrap();
        fs::write(d.join(APP_EXE), ver).unwrap();
        l.set_pointer("current", Some(&v(ver))).unwrap();
    }

    #[test]
    fn stage_switch_and_rollback() {
        let root = tempfile::tempdir().unwrap();
        let l = InstallLayout::new(root.path());
        install(&l, "0.1.0");

        let pkg = root.path().join("pkg.zip");
        make_zip(
            &pkg,
            &[
                ("starlight.exe", b"0.2.0"),
                ("ui/dist/index.html", b"<html>"),
            ],
        );
        l.stage_zip(&pkg, &v("0.2.0")).unwrap();
        // Staging does not switch anything yet.
        assert_eq!(l.current(), Some(v("0.1.0")));
        assert_eq!(l.next(), Some(v("0.2.0")));
        assert!(l.app_dir(&v("0.2.0")).join("ui/dist/index.html").is_file());

        let sw = l.apply_pending().unwrap().unwrap();
        assert_eq!(
            sw,
            Switched {
                from: Some(v("0.1.0")),
                to: v("0.2.0")
            }
        );
        assert_eq!(l.current(), Some(v("0.2.0")));
        assert_eq!(l.previous(), Some(v("0.1.0")));
        assert_eq!(l.next(), None);
        assert_eq!(l.launch_target().unwrap().0, v("0.2.0"));
        // Idempotent.
        assert_eq!(l.apply_pending().unwrap(), None);

        let back = l.rollback().unwrap();
        assert_eq!(back, v("0.1.0"));
        assert_eq!(l.current(), Some(v("0.1.0")));
        assert_eq!(l.blocked(), Some(v("0.2.0")));
        assert!(l.app_dir(&v("0.1.0")).join(APP_EXE).is_file());
        assert!(l.rollback().is_err(), "no previous after rollback");
    }

    #[test]
    fn apply_pending_ignores_incomplete_stage() {
        let root = tempfile::tempdir().unwrap();
        let l = InstallLayout::new(root.path());
        install(&l, "0.1.0");
        fs::create_dir_all(l.app_dir(&v("0.2.0"))).unwrap(); // no exe
        l.set_pointer("next", Some(&v("0.2.0"))).unwrap();
        assert_eq!(l.apply_pending().unwrap(), None);
        assert_eq!(l.current(), Some(v("0.1.0")));
        assert_eq!(l.next(), None);
    }

    #[test]
    fn corrupt_pointer_falls_back_to_newest_valid_app() {
        let root = tempfile::tempdir().unwrap();
        let l = InstallLayout::new(root.path());
        install(&l, "0.1.0");
        install(&l, "0.1.2");
        fs::write(root.path().join("current"), "..\\..\\evil").unwrap();
        assert_eq!(l.current(), None);
        assert_eq!(l.launch_target().unwrap().0, v("0.1.2"));
    }

    #[test]
    fn zip_slip_and_missing_exe_are_rejected() {
        let root = tempfile::tempdir().unwrap();
        let l = InstallLayout::new(root.path());
        install(&l, "0.1.0");
        let pkg = root.path().join("evil.zip");
        make_zip(&pkg, &[("starlight.exe", b"x"), ("../../escape.txt", b"x")]);
        assert!(l.stage_zip(&pkg, &v("0.2.0")).is_err());
        assert!(!root.path().join("app-0.2.0").exists());
        assert!(!root.path().join("staging-app-0.2.0").exists());
        assert_eq!(l.next(), None);

        make_zip(&pkg, &[("readme.txt", b"x")]);
        assert!(l.stage_zip(&pkg, &v("0.2.0")).is_err());
    }

    #[test]
    fn prune_keeps_current_previous_next() {
        let root = tempfile::tempdir().unwrap();
        let l = InstallLayout::new(root.path());
        install(&l, "0.1.0");
        install(&l, "0.2.0");
        install(&l, "0.3.0");
        l.set_pointer("previous", Some(&v("0.2.0"))).unwrap();
        l.prune();
        assert!(!l.app_dir(&v("0.1.0")).exists());
        assert!(l.app_dir(&v("0.2.0")).exists());
        assert!(l.app_dir(&v("0.3.0")).exists());
    }

    #[test]
    fn prune_waits_for_layout_lock_and_never_sees_staging_as_app() {
        let root = tempfile::tempdir().unwrap();
        let l = InstallLayout::new(root.path());
        install(&l, "0.1.0");
        install(&l, "0.2.0"); // current = 0.2.0; 0.1.0 is prunable
        // A concurrent stage in "another process" holds the lock: prune must not
        // touch anything (it would otherwise delete a just-renamed app-<v>).
        let r = root.path().to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            let _g = LayoutLock::acquire(&r, lock::DEFAULT_WAIT).unwrap();
            tx.send(()).unwrap();
            done_rx.recv().unwrap();
        });
        rx.recv().unwrap();
        l.prune();
        assert!(l.app_dir(&v("0.1.0")).exists(), "prune must skip while locked");
        done_tx.send(()).unwrap();
        holder.join().unwrap();

        // Stale staging leftovers are cleaned, and never launched.
        let stale = root.path().join(format!("{STAGING_PREFIX}0.3.0"));
        fs::create_dir_all(&stale).unwrap();
        fs::write(stale.join(APP_EXE), b"half").unwrap();
        fs::remove_file(root.path().join("current")).unwrap();
        assert_eq!(l.launch_target().unwrap().0, v("0.2.0"));
        l.set_pointer("current", Some(&v("0.2.0"))).unwrap();
        l.prune();
        assert!(!stale.exists());
        assert!(!l.app_dir(&v("0.1.0")).exists());
        assert!(l.app_dir(&v("0.2.0")).exists());
    }
}
