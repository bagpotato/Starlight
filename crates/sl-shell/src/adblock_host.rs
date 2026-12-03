//! Shared ad/tracker blocker (PLAN.md §7 "Bloqueador"): one `Arc<Blocker>` for every tile,
//! created at start with the built-in fallback list (instant), then — in the background —
//! the cached/compiled EasyList + EasyPrivacy engine from `%LOCALAPPDATA%\Starlight\adblock`
//! and a list update right away and every 24 h (`sl_adblock::Updater`, HTTPS only).
//!
//! The switch and the per-site allowlist live in sl-core settings (`adblockEnabled`,
//! `adblockAllowlist`), read at start and written by `adblock.*`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use sl_adblock::{Blocker, ListSource, Updater};
use sl_ipc::AdblockState;

pub const ENABLED_KEY: &str = "adblockEnabled";
pub const ALLOWLIST_KEY: &str = "adblockAllowlist";
/// Lists are checked again after this long (each list also honours its own `! Expires`).
pub const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Persisted preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdblockPrefs {
    pub enabled: bool,
    pub allowlist: Vec<String>,
}

impl Default for AdblockPrefs {
    fn default() -> Self {
        Self { enabled: true, allowlist: Vec::new() }
    }
}

impl AdblockPrefs {
    pub fn read(s: &sl_core::Store) -> Self {
        let get = |k: &str| s.settings().get_json(k).ok().flatten();
        Self {
            enabled: get(ENABLED_KEY).and_then(|v| v.as_bool()).unwrap_or(true),
            allowlist: get(ALLOWLIST_KEY)
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        }
    }

    /// Applies a raw `store.settings.setKey` value for one of our keys (UI compatibility).
    pub fn apply_setting(blocker: &Blocker, key: &str, value: &Value) {
        match key {
            ENABLED_KEY => {
                if let Some(on) = value.as_bool() {
                    blocker.set_enabled(on);
                }
            }
            ALLOWLIST_KEY => {
                if let Some(a) = value.as_array() {
                    blocker.set_allowed_sites(a.iter().filter_map(Value::as_str));
                }
            }
            _ => {}
        }
    }
}

pub fn state(b: &Blocker) -> AdblockState {
    AdblockState { enabled: b.is_enabled(), allowlist: b.allowed_sites(), session_total: b.stats().session_total() }
}

/// Creates the blocker and starts the background loader/updater on `rt`.
pub fn start(rt: &tokio::runtime::Handle, data_dir: Option<PathBuf>, prefs: &AdblockPrefs) -> Arc<Blocker> {
    let blocker = Arc::new(Blocker::with_fallback());
    blocker.set_enabled(prefs.enabled);
    blocker.set_allowed_sites(prefs.allowlist.iter());
    let Some(dir) = data_dir.map(|d| d.join("adblock")) else {
        tracing::warn!("sin carpeta de datos: el bloqueador solo usa la lista integrada");
        return blocker;
    };
    let fetcher = match sl_adblock::http::ReqwestFetcher::new() {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("bloqueador: cliente HTTPS no disponible ({e:?}); solo lista integrada");
            return blocker;
        }
    };
    let updater = match Updater::new(fetcher, &dir, ListSource::defaults(false)) {
        Ok(u) => Arc::new(u),
        Err(e) => {
            tracing::warn!(dir = %dir.display(), "bloqueador: {e}; solo lista integrada");
            return blocker;
        }
    };
    let (b, rt) = (blocker.clone(), rt.clone());
    // A plain background thread drives the async updater with `block_on` (its futures are
    // not `Send`-general enough for `spawn`); the HTTP I/O runs on the runtime's workers.
    let spawned = std::thread::Builder::new().name("sl-adblock".into()).spawn(move || {
        let (engine, origin) = updater.load_engine();
        b.replace_engine(engine);
        tracing::info!(?origin, "bloqueador: motor cargado");
        loop {
            let report = rt.block_on(updater.update_and_reload(&b, false));
            tracing::info!(cambiado = report.changed(), "bloqueador: listas comprobadas");
            std::thread::sleep(UPDATE_INTERVAL);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("bloqueador: no se pudo iniciar el actualizador: {e}");
    }
    blocker
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prefs_round_trip_through_settings() {
        let s = sl_core::Store::open_in_memory().unwrap();
        assert_eq!(AdblockPrefs::read(&s), AdblockPrefs::default());
        s.settings().set_json(ENABLED_KEY, &json!(false)).unwrap();
        s.settings().set_json(ALLOWLIST_KEY, &json!(["example.com", 3])).unwrap();
        let p = AdblockPrefs::read(&s);
        assert!(!p.enabled);
        assert_eq!(p.allowlist, vec!["example.com".to_owned()]);

        let b = Blocker::with_fallback();
        AdblockPrefs::apply_setting(&b, ENABLED_KEY, &json!(false));
        assert!(!b.is_enabled());
        AdblockPrefs::apply_setting(&b, ALLOWLIST_KEY, &json!(["https://www.Example.com/x"]));
        assert_eq!(state(&b).allowlist, vec!["example.com".to_owned()]);
    }
}
