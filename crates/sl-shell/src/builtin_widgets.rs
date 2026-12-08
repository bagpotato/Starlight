//! Factory widgets (PLAN.md §8.1): the eight `.slw` packages built by
//! `packages/widgets-builtin` are installed at startup through the normal widget host path
//! ([`WidgetCore::install_verified`]: signer pin check → copy under the widgets root → sl-core
//! record → mount), on the widget worker thread, before it serves any call.
//!
//! **Where they come from** ([`builtin_dir`]):
//! * release: `<exe_dir>/widgets-builtin/*.slw` (staged by `installer/build.ps1` into
//!   `app-<ver>/widgets-builtin/`, shipped in the update zip and the NSIS setup);
//!   on Linux also `<prefix>/share/starlight/widgets-builtin/` (`packaging/linux/install.sh`);
//! * debug builds only, as a fallback: the workspace's `packages/widgets-builtin/release/`
//!   (same rule as `ui/dist` in `sl-engine`: release binaries never look at the source tree).
//!
//! **Trust model.** The factory packages are unsigned (`npm run pack-all` packs them without
//! a key) and an unsigned `.slw` is always rejected by `UnverifiedPackage::verify`. The
//! exemption lives only here and is scoped to:
//! * files directly inside the built-in directory (regular files, no links; the canonical
//!   parent must be that directory), named exactly `<id>-<version>.slw`;
//! * ids starting with [`RESERVED_PREFIX`] (`starlight.builtin.`).
//!
//! Everything else (size/zip-bomb/path limits of `read_slw`, manifest validation, signer pin)
//! is unchanged. A built-in that *does* carry `signature.json` must verify against its own key
//! (integrity) and that key becomes the pin. User installs (`widgets.install`) keep their
//! policy untouched and, outside developer mode, may not use the reserved prefix
//! ([`check_external_id`]), so nothing installed by the user can pose as a factory widget.
//!
//! **Idempotency** ([`decide`]): the setting [`SEEDED_KEY`] (`{id: version}`, host-owned like
//! every `sl.*` key) remembers what was seeded. Not installed + never seeded → install; not
//! installed + seeded → the user uninstalled it, left alone; installed with the same signer
//! pin → upgraded only when the shipped version is newer; installed with another signer →
//! never touched. Upgrades keep the enabled flag and grants (same path as a user upgrade).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::Value;
use sl_ipc::RpcError;
use sl_widgets::package::SIGNATURE_FILE;
use sl_widgets::{PackageLimits, TrustPolicy, VerifiedPackage, package_digest, read_slw};

use crate::widget_host::WidgetCore;

/// Id prefix reserved for factory widgets.
pub const RESERVED_PREFIX: &str = "starlight.builtin.";
/// Folder next to the executable with the factory `.slw` files.
pub const BUILTIN_DIR_NAME: &str = "widgets-builtin";
/// `{ id: version }`: factory widgets already seeded (host-owned `sl.*` key).
pub const SEEDED_KEY: &str = "sl.widgets.builtin";
/// Retired factory widget IDs automatically uninstalled on startup (if unsigned).
pub const RETIRED_BUILTINS: &[&str] = &["starlight.builtin.rss"];
/// At most this many factory packages are considered.
const MAX_BUILTINS: usize = 64;

pub fn is_reserved(id: &str) -> bool {
    id.starts_with(RESERVED_PREFIX)
}

/// User installs (`widgets.install`) may not use the reserved prefix outside developer mode.
pub fn check_external_id(id: &str, developer_mode: bool) -> Result<(), RpcError> {
    if is_reserved(id) && !developer_mode {
        return Err(RpcError::new(
            "invalidPackage",
            format!("el id `{id}` está reservado para los widgets integrados"),
        ));
    }
    Ok(())
}

/// The built-in folder: next to the executable, or (debug builds only) the workspace's
/// `packages/widgets-builtin/release`. Canonical.
pub fn builtin_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Some(d) = usable_dir(&dir.join(BUILTIN_DIR_NAME))
    {
        return Some(d);
    }
    // Linux FHS install: `<prefix>/bin/starlight` + `<prefix>/share/starlight/widgets-builtin`.
    if cfg!(target_os = "linux")
        && let Ok(exe) = std::env::current_exe()
        && let Some(prefix) = exe.parent().and_then(Path::parent)
        && let Some(d) = usable_dir(&prefix.join("share").join("starlight").join(BUILTIN_DIR_NAME))
    {
        return Some(d);
    }
    if cfg!(debug_assertions) {
        return usable_dir(&workspace_release_dir());
    }
    None
}

fn workspace_release_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("packages").join("widgets-builtin").join("release")
}

fn usable_dir(p: &Path) -> Option<PathBuf> {
    p.is_dir().then(|| p.canonicalize().ok()).flatten()
}

/// Candidate files in `dir`: regular files (not links) named `starlight.builtin.*.slw`, sorted.
pub fn discover(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| e.file_name().to_str().is_some_and(|n| is_reserved(n) && n.ends_with(".slw")))
        .map(|e| e.path())
        .collect();
    out.sort();
    if out.len() > MAX_BUILTINS {
        tracing::warn!(count = out.len(), "demasiados widgets integrados: se ignoran los sobrantes");
        out.truncate(MAX_BUILTINS);
    }
    out
}

/// Reads one factory package with the scoped trust exemption (see the module docs).
pub fn load(dir: &Path, path: &Path) -> Result<VerifiedPackage, String> {
    let dir = dir.canonicalize().map_err(|e| format!("carpeta de integrados: {e}"))?;
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() {
        return Err("no es un archivo normal".into());
    }
    let file = path.canonicalize().map_err(|e| e.to_string())?;
    if file.parent() != Some(dir.as_path()) {
        return Err("fuera de la carpeta de integrados".into());
    }
    let pkg = read_slw(&file, &PackageLimits::default()).map_err(|e| e.to_string())?;
    let id = pkg.manifest.id().to_owned();
    if !is_reserved(&id) {
        return Err(format!("el id `{id}` no es de un widget integrado"));
    }
    let expected = format!("{id}-{}.slw", pkg.manifest.manifest.version);
    if file.file_name().and_then(|n| n.to_str()) != Some(expected.as_str()) {
        return Err(format!("el archivo debería llamarse `{expected}`"));
    }
    match pkg.files.get(SIGNATURE_FILE) {
        None => {
            let digest = package_digest(&pkg.files);
            Ok(VerifiedPackage { manifest: pkg.manifest, files: pkg.files, signer: None, digest })
        }
        Some(raw) => {
            let key = signature_key(raw).ok_or("signature.json no válido")?;
            pkg.verify(&TrustPolicy { developer_mode: false, trusted_keys: vec![key] }).map_err(|e| e.to_string())
        }
    }
}

fn signature_key(raw: &[u8]) -> Option<[u8; 32]> {
    let v: Value = serde_json::from_slice(raw).ok()?;
    B64.decode(v.get("publicKey")?.as_str()?).ok()?.try_into().ok()
}

/// What to do with one factory package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Upgrade,
    /// Installed, same signer, shipped version not newer.
    UpToDate,
    /// Seeded before and no longer installed: the user removed it.
    RemovedByUser,
    /// Installed with another signer pin: not ours to replace.
    Foreign,
}

/// `installed` = installed version and its signer pin.
pub fn decide(installed: Option<(&str, Option<[u8; 32]>)>, was_seeded: bool, version: &str, signer: Option<[u8; 32]>) -> Action {
    match installed {
        None if was_seeded => Action::RemovedByUser,
        None => Action::Install,
        Some((_, pin)) if pin != signer => Action::Foreign,
        Some((current, _)) => match compare_versions(version, current) {
            Some(Ordering::Greater) => Action::Upgrade,
            _ => Action::UpToDate,
        },
    }
}

/// `MAJOR.MINOR.PATCH[-pre]` (1–4 numeric parts); a pre-release sorts before its release.
/// `None` if either side does not parse (never upgrade on doubt).
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    fn parse(v: &str) -> Option<([u64; 4], Option<&str>)> {
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p)),
            Some(_) => return None,
            None => (v, None),
        };
        let mut n = [0u64; 4];
        let mut count = 0;
        for (i, part) in core.split('.').enumerate() {
            if i >= 4 || part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            n[i] = part.parse().ok()?;
            count += 1;
        }
        (count > 0).then_some((n, pre))
    }
    let (na, pa) = parse(a)?;
    let (nb, pb) = parse(b)?;
    Some(na.cmp(&nb).then_with(|| match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => x.cmp(y),
    }))
}

/// Result of one [`seed`] pass.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SeedReport {
    pub installed: Vec<String>,
    pub upgraded: Vec<String>,
    pub unchanged: usize,
    pub failed: usize,
}

/// Installs / upgrades the factory packages found in `dir` (see the module docs).
pub fn seed(core: &mut WidgetCore, dir: &Path) -> SeedReport {
    let store = core.shared_store();
    let read_seeded = || {
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .get_json(SEEDED_KEY)
            .ok()
            .flatten()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    };
    let mut seeded = read_seeded();
    let before = seeded.clone();
    let mut report = SeedReport::default();
    for id in RETIRED_BUILTINS {
        let installed = store.lock().unwrap_or_else(|e| e.into_inner()).widget_packages().get(id).ok().flatten();
        if installed.is_some() && matches!(core.installed_pin(id), Ok(None)) {
            if let Err(e) = core.handle(sl_ipc::Method::WidgetsUninstall(sl_ipc::WidgetIdParams { id: (*id).to_owned() })) {
                tracing::warn!(widget = %id, "widget integrado retirado no desinstalado: {}", e.message);
            } else {
                seeded.remove(*id);
            }
        } else if installed.is_none() {
            seeded.remove(*id);
        }
    }
    for path in discover(dir) {
        let pkg = match load(dir, &path) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(path = %path.display(), "widget integrado ignorado: {e}");
                report.failed += 1;
                continue;
            }
        };
        let id = pkg.manifest.id().to_owned();
        let version = pkg.manifest.manifest.version.clone();
        let installed = store.lock().unwrap_or_else(|e| e.into_inner()).widget_packages().get(&id);
        let installed = match installed {
            Ok(i) => i,
            Err(e) => {
                tracing::warn!(widget = %id, "widget integrado: no se pudo leer la base de datos: {e}");
                report.failed += 1;
                continue;
            }
        };
        let pin = match core.installed_pin(&id) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(widget = %id, "widget integrado: {}", e.message);
                report.failed += 1;
                continue;
            }
        };
        let action = decide(installed.as_ref().map(|p| (p.version.as_str(), pin)), seeded.contains_key(&id), &version, pkg.signer);
        match action {
            Action::Install | Action::Upgrade => match core.install_verified(pkg) {
                Ok(_) => {
                    seeded.insert(id.clone(), Value::String(version));
                    if action == Action::Install { report.installed.push(id) } else { report.upgraded.push(id) }
                }
                Err(e) => {
                    tracing::warn!(widget = %id, "widget integrado no instalado: {}", e.message);
                    report.failed += 1;
                }
            },
            Action::UpToDate => {
                // Adopted (e.g. installed before seeding existed): remember it so that a later
                // uninstall is respected.
                if let Some(p) = &installed {
                    seeded.entry(id).or_insert_with(|| Value::String(p.version.clone()));
                }
                report.unchanged += 1;
            }
            Action::RemovedByUser | Action::Foreign => {
                tracing::debug!(widget = %id, ?action, "widget integrado no tocado");
                report.unchanged += 1;
            }
        }
    }
    if seeded != before
        && let Err(e) = store.lock().unwrap_or_else(|e| e.into_inner()).settings().set_json(SEEDED_KEY, &Value::Object(seeded))
    {
        tracing::warn!("no se pudo guardar {SEEDED_KEY}: {e}");
    }
    // The UI reads the state with `widgets.list`, which the worker only serves after this.
    let _ = core.take_out();
    report
}

/// Startup hook (widget worker thread, before the first call).
pub fn seed_at_startup(core: &mut WidgetCore) {
    let Some(dir) = builtin_dir() else {
        tracing::info!("no hay carpeta de widgets integrados");
        return;
    };
    let r = seed(core, &dir);
    tracing::info!(
        dir = %dir.display(),
        installed = r.installed.len(),
        upgraded = r.upgraded.len(),
        unchanged = r.unchanged,
        failed = r.failed,
        "widgets integrados"
    );
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use ed25519_dalek::SigningKey;
    use serde_json::json;
    use sl_core::Store;
    use sl_ipc::{Method, WidgetDeveloperModeParams, WidgetIdParams, WidgetInstallSource};
    use sl_widgets::rpc::{GeoPosition, RpcError as WRpcError, SystemMetrics};
    use sl_widgets::{HopRequest, HopResponse, NetIo, sign_package, write_slw};

    use super::*;
    use crate::widget_host::{CoreDeps, DEV_KEYS_FILE};

    struct NoNet;
    impl NetIo for NoNet {
        fn resolve(&mut self, _: &str, _: u16) -> std::io::Result<Vec<std::net::IpAddr>> {
            Ok(vec![])
        }
        fn send(&mut self, _: &HopRequest) -> Result<HopResponse, WRpcError> {
            panic!("must never connect");
        }
    }

    struct Fx {
        dir: PathBuf,
        core: WidgetCore,
    }

    impl Drop for Fx {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Fx {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("sl-shell-builtin-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for d in ["root", "data", "builtin", "user"] {
                std::fs::create_dir_all(dir.join(d)).unwrap();
            }
            let core = WidgetCore::new(CoreDeps {
                store: Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
                root: Some(dir.join("root").canonicalize().unwrap()),
                data_dir: Some(dir.join("data")),
                resources: Arc::default(),
                net: Box::new(NoNet),
                audio: Arc::default(),
                geo: Box::new(|| Ok(GeoPosition { latitude: 0.0, longitude: 0.0, accuracy_m: 1.0 })),
                system: Box::new(|| {
                    Ok(SystemMetrics { cpu_percent: 10.0, ram_used_gb: 4.0, ram_total_gb: 16.0, ram_percent: 25.0, cores: 8 })
                }),
                fetch_pool: None,
            });
            Self { dir, core }
        }
        fn builtin(&self) -> PathBuf {
            self.dir.join("builtin")
        }
        fn versions(&self) -> BTreeMap<String, String> {
            self.core.list_state().packages.into_iter().map(|p| (p.id, p.version)).collect()
        }
    }

    fn files(id: &str, version: &str) -> BTreeMap<String, Vec<u8>> {
        let m = json!({
            "id": id, "name": "Prueba", "version": version, "apiVersion": 1, "entry": "dist/index.js",
            "permissions": ["storage"], "size": {"default": [2, 2]}
        });
        let mut f = BTreeMap::new();
        f.insert("manifest.json".to_owned(), serde_json::to_vec(&m).unwrap());
        f.insert("dist/index.js".to_owned(), b"void 0;".to_vec());
        f
    }

    /// Writes `<dir>/<id>-<version>.slw` (or `name` when given).
    fn slw(dir: &Path, id: &str, version: &str, key: Option<&SigningKey>, name: Option<&str>) -> PathBuf {
        let mut f = files(id, version);
        if let Some(k) = key {
            sign_package(&mut f, k);
        }
        let out = dir.join(name.map_or_else(|| format!("{id}-{version}.slw"), str::to_owned));
        write_slw(&f, &out).unwrap();
        out
    }

    fn clear(dir: &Path) {
        for e in std::fs::read_dir(dir).unwrap() {
            std::fs::remove_file(e.unwrap().path()).unwrap();
        }
    }

    #[test]
    fn factory_packages_install_once_and_are_idempotent() {
        let mut fx = Fx::new("factory");
        let dir = usable_dir(&workspace_release_dir()).expect("packages/widgets-builtin/release");
        assert_eq!(discover(&dir).len(), 8, "the eight factory .slw files");
        let r = seed(&mut fx.core, &dir);
        assert_eq!((r.installed.len(), r.upgraded.len(), r.failed), (8, 0, 0), "{r:?}");
        let state = fx.core.list_state();
        assert_eq!(state.packages.len(), 8);
        assert!(state.packages.iter().all(|p| p.enabled && p.signer.is_none() && is_reserved(&p.id)));
        for name in ["buscador", "calendario", "descargas", "marcadores", "monitor", "musica", "portapapeles", "tiempo"] {
            assert!(state.packages.iter().any(|p| p.id == format!("{RESERVED_PREFIX}{name}")), "{name}");
        }
        // Second start: nothing reinstalled.
        let r = seed(&mut fx.core, &dir);
        assert_eq!(r, SeedReport { installed: vec![], upgraded: vec![], unchanged: 8, failed: 0 });
        assert!(fx.core.take_out().is_empty(), "no startup events left behind");
    }

    #[test]
    fn retired_builtins_are_uninstalled_automatically() {
        let mut fx = Fx::new("retired");
        let b = fx.builtin();
        slw(&b, "starlight.builtin.rss", "1.0.1", None, None);
        assert_eq!(seed(&mut fx.core, &b).installed, vec!["starlight.builtin.rss".to_owned()]);
        assert!(fx.versions().contains_key("starlight.builtin.rss"));

        // Running seed again checks RETIRED_BUILTINS and removes unsigned factory RSS.
        clear(&b);
        seed(&mut fx.core, &b);
        assert!(!fx.versions().contains_key("starlight.builtin.rss"));

        // A developer-signed package sharing the retired id is never touched.
        let key = SigningKey::from_bytes(&[9; 32]);
        std::fs::write(fx.dir.join("data").join(DEV_KEYS_FILE), format!("{}\n", B64.encode(key.verifying_key().as_bytes())))
            .unwrap();
        fx.core.handle(Method::WidgetsSetDeveloperMode(WidgetDeveloperModeParams { on: true })).unwrap();
        let dev = slw(&fx.dir.join("user"), "starlight.builtin.rss", "1.0.1", Some(&key), None);
        fx.core.install(WidgetInstallSource::Slw, &dev).unwrap();
        seed(&mut fx.core, &b);
        assert!(fx.versions().contains_key("starlight.builtin.rss"));
    }

    #[test]
    fn a_builtin_the_user_removed_stays_removed() {
        let mut fx = Fx::new("removed");
        let b = fx.builtin();
        slw(&b, "starlight.builtin.a", "1.0.0", None, None);
        slw(&b, "starlight.builtin.b", "1.0.0", None, None);
        assert_eq!(seed(&mut fx.core, &b).installed.len(), 2);
        fx.core.handle(Method::WidgetsUninstall(WidgetIdParams { id: "starlight.builtin.a".into() })).unwrap();
        let r = seed(&mut fx.core, &b);
        assert!(r.installed.is_empty() && r.unchanged == 2, "{r:?}");
        assert_eq!(fx.versions().keys().cloned().collect::<Vec<_>>(), vec!["starlight.builtin.b".to_owned()]);
        // Even a newer shipped version does not bring it back.
        clear(&b);
        slw(&b, "starlight.builtin.a", "2.0.0", None, None);
        assert!(seed(&mut fx.core, &b).installed.is_empty());
        assert!(!fx.versions().contains_key("starlight.builtin.a"));
    }

    #[test]
    fn upgrades_only_to_newer_versions_and_keeps_disabled_state() {
        let mut fx = Fx::new("upgrade");
        let b = fx.builtin();
        slw(&b, "starlight.builtin.t", "1.0.0", None, None);
        seed(&mut fx.core, &b);
        fx.core
            .handle(Method::WidgetsSetEnabled(sl_ipc::WidgetEnabledParams { id: "starlight.builtin.t".into(), enabled: false }))
            .unwrap();
        clear(&b);
        slw(&b, "starlight.builtin.t", "1.1.0", None, None);
        let r = seed(&mut fx.core, &b);
        assert_eq!(r.upgraded, vec!["starlight.builtin.t".to_owned()]);
        assert_eq!(fx.versions()["starlight.builtin.t"], "1.1.0");
        assert!(!fx.core.list_state().packages[0].enabled, "upgrade keeps the user's choice");
        clear(&b);
        slw(&b, "starlight.builtin.t", "1.0.5", None, None);
        let r = seed(&mut fx.core, &b);
        assert!(r.upgraded.is_empty() && r.installed.is_empty());
        assert_eq!(fx.versions()["starlight.builtin.t"], "1.1.0", "never downgraded");
    }

    #[test]
    fn trust_exemption_is_scoped_to_the_builtin_folder_and_prefix() {
        let mut fx = Fx::new("scope");
        let b = fx.builtin();
        // Wrong prefix: not even discovered; and `load` refuses it anyway.
        let other = slw(&b, "dev.test.w", "1.0.0", None, None);
        assert!(load(&b, &other).is_err());
        // File name that does not match the manifest.
        slw(&b, "starlight.builtin.y", "1.0.0", None, Some("starlight.builtin.x-1.0.0.slw"));
        // A file outside the folder.
        let outside = slw(&fx.dir.join("user"), "starlight.builtin.z", "1.0.0", None, None);
        assert!(load(&b, &outside).is_err());
        let r = seed(&mut fx.core, &b);
        assert_eq!((r.installed.len(), r.failed), (0, 1), "{r:?}");
        assert!(fx.versions().is_empty());

        // The user path keeps its policy: unsigned .slw is `unsigned`, the reserved prefix is
        // refused outside developer mode, and developer mode still never accepts unsigned .slw.
        let user = slw(&fx.dir.join("user"), "dev.test.u", "1.0.0", None, None);
        assert_eq!(fx.core.install(WidgetInstallSource::Slw, &user).unwrap_err().code, "unsigned");
        assert_eq!(fx.core.install(WidgetInstallSource::Slw, &outside).unwrap_err().code, "invalidPackage");
        fx.core.handle(Method::WidgetsSetDeveloperMode(WidgetDeveloperModeParams { on: true })).unwrap();
        assert_eq!(fx.core.install(WidgetInstallSource::Slw, &outside).unwrap_err().code, "unsigned");
        assert!(fx.versions().is_empty());
    }

    #[test]
    fn signed_builtins_must_verify_and_foreign_pins_are_never_replaced() {
        let mut fx = Fx::new("signed");
        let b = fx.builtin();
        let key = SigningKey::from_bytes(&[7; 32]);
        // Tampered signed built-in: rejected.
        let mut f = files("starlight.builtin.s", "1.0.0");
        sign_package(&mut f, &key);
        f.insert("dist/index.js".into(), b"tampered".to_vec());
        let tampered = b.join("starlight.builtin.s-1.0.0.slw");
        write_slw(&f, &tampered).unwrap();
        assert!(load(&b, &tampered).is_err());
        clear(&b);

        // A developer installs a signed package with a reserved id (developer mode + dev key);
        // an unsigned factory package with a higher version must not replace it.
        std::fs::write(fx.dir.join("data").join(DEV_KEYS_FILE), format!("{}\n", B64.encode(key.verifying_key().as_bytes())))
            .unwrap();
        fx.core.handle(Method::WidgetsSetDeveloperMode(WidgetDeveloperModeParams { on: true })).unwrap();
        let dev = slw(&fx.dir.join("user"), "starlight.builtin.s", "1.0.0", Some(&key), None);
        fx.core.install(WidgetInstallSource::Slw, &dev).unwrap();
        slw(&b, "starlight.builtin.s", "9.0.0", None, None);
        let r = seed(&mut fx.core, &b);
        assert!(r.upgraded.is_empty() && r.installed.is_empty(), "{r:?}");
        assert_eq!(fx.versions()["starlight.builtin.s"], "1.0.0");
        clear(&b);
        // Signed by the pinned key and newer: a regular upgrade.
        slw(&b, "starlight.builtin.s", "1.2.0", Some(&key), None);
        assert_eq!(seed(&mut fx.core, &b).upgraded, vec!["starlight.builtin.s".to_owned()]);
        assert_eq!(fx.versions()["starlight.builtin.s"], "1.2.0");
    }

    #[test]
    fn decisions() {
        let k = Some([1; 32]);
        assert_eq!(decide(None, false, "1.0.0", None), Action::Install);
        assert_eq!(decide(None, true, "1.0.0", None), Action::RemovedByUser);
        assert_eq!(decide(Some(("1.0.0", None)), true, "1.0.1", None), Action::Upgrade);
        assert_eq!(decide(Some(("1.0.0", None)), false, "1.0.0", None), Action::UpToDate);
        assert_eq!(decide(Some(("1.0.0", k)), true, "2.0.0", None), Action::Foreign);
        assert_eq!(decide(Some(("1.0.0", None)), true, "2.0.0", k), Action::Foreign);
    }

    #[test]
    fn version_ordering() {
        use Ordering::*;
        assert_eq!(compare_versions("1.0.0", "1.0.0"), Some(Equal));
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Some(Greater));
        assert_eq!(compare_versions("1.0", "1.0.0"), Some(Equal));
        assert_eq!(compare_versions("1.0.0-beta.1", "1.0.0"), Some(Less));
        assert_eq!(compare_versions("1.0.0-beta.2", "1.0.0-beta.1"), Some(Greater));
        assert_eq!(compare_versions("2.0.0", "10.0.0"), Some(Less));
        for bad in ["", "1..0", "x.1", "1.0.0-", "1.2.3.4.5", "+1.0"] {
            assert_eq!(compare_versions(bad, "1.0.0"), None, "{bad}");
        }
    }

    #[test]
    fn external_ids_with_the_reserved_prefix() {
        assert!(check_external_id("com.acme.weather", false).is_ok());
        assert_eq!(check_external_id("starlight.builtin.rss", false).unwrap_err().code, "invalidPackage");
        assert!(check_external_id("starlight.builtin.rss", true).is_ok());
    }
}
