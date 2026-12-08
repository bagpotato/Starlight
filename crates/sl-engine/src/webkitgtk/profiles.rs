//! Browsing profiles as WebKit network sessions.
//!
//! | Profile                         | Session                                              |
//! |---------------------------------|------------------------------------------------------|
//! | default / named (`p-...`)       | persistent: `<data>/web/<name>/{data,cache}`         |
//! | private (InPrivate spaces)      | ephemeral: nothing touches the disk, gone on close   |
//! | the UI                          | persistent: `<data>/web/starlight-ui/...`, own context |
//!
//! Browser extensions (WebView2 only) are reported as unsupported.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sl_ipc::codes;
use webkit6::{WebsiteDataTypes, glib};

use crate::host::{ClearKinds, ProfileKey, ProfileOp, profile_key};
use crate::EngineError;

/// Folder name of the default profile.
const DEFAULT_DIR: &str = "default";

pub struct Profiles {
    /// `<data>/web` (None: every session is ephemeral).
    root: Option<PathBuf>,
    sessions: HashMap<ProfileKey, webkit6::NetworkSession>,
}

impl Profiles {
    pub fn new(data_dir: Option<&Path>) -> Self {
        let root = data_dir.map(|d| d.join("web"));
        Self { root, sessions: HashMap::new() }
    }

    fn dirs(&self, name: &str) -> Option<(PathBuf, PathBuf)> {
        let base = self.root.as_ref()?.join(name);
        Some((base.join("data"), base.join("cache")))
    }

    fn configure(session: &webkit6::NetworkSession) {
        session.set_tls_errors_policy(webkit6::TLSErrorsPolicy::Fail);
        session.set_itp_enabled(true);
        if let Some(m) = session.website_data_manager() {
            m.set_favicons_enabled(true);
        }
    }

    fn persistent(&self, name: &str) -> webkit6::NetworkSession {
        match self.dirs(name) {
            Some((data, cache)) => {
                let (d, c) = (data.to_string_lossy(), cache.to_string_lossy());
                webkit6::NetworkSession::new(Some(&d), Some(&c))
            }
            None => {
                tracing::warn!(profile = name, "sin carpeta de datos: perfil efímero");
                webkit6::NetworkSession::new_ephemeral()
            }
        }
    }

    /// The session of the UI webviews (never shared with tiles).
    pub fn ui_session(&self) -> webkit6::NetworkSession {
        let s = self.persistent(crate::policy::UI_PROFILE_NAME);
        Self::configure(&s);
        s
    }

    /// The session of a tile profile, created on first use (`true` = just created).
    pub fn session(&mut self, key: &ProfileKey) -> (webkit6::NetworkSession, bool) {
        if let Some(s) = self.sessions.get(key) {
            return (s.clone(), false);
        }
        let s = if key.private {
            webkit6::NetworkSession::new_ephemeral()
        } else {
            self.persistent(key.name.as_deref().unwrap_or(DEFAULT_DIR))
        };
        Self::configure(&s);
        tracing::info!(profile = ?key.name, private = key.private, "sesión de red creada");
        self.sessions.insert(key.clone(), s.clone());
        (s, true)
    }

    /// Drops a private session once its last tile closed: its data is gone.
    pub fn release_private(&mut self, key: &ProfileKey) {
        if key.private && self.sessions.remove(key).is_some() {
            tracing::info!(profile = ?key.name, "sesión privada descartada");
        }
    }

    /// Runs a profile operation. Completions run on the UI thread.
    pub fn run(&mut self, profile_id: Option<&str>, private: bool, op: ProfileOp) {
        let key = match profile_key(profile_id, private) {
            Ok(k) => k,
            Err(e) => return op.fail(e),
        };
        match op {
            ProfileOp::ListExtensions(done) => done(Ok(Vec::new())),
            op @ (ProfileOp::AddExtension { .. }
            | ProfileOp::SetExtensionEnabled { .. }
            | ProfileOp::RemoveExtension { .. }) => {
                op.fail(EngineError::unsupported("Las extensiones del navegador"));
            }
            ProfileOp::ClearData { kinds, range_ms, done } => {
                let (session, _) = self.session(&key);
                clear(&session, kinds, range_ms, done);
            }
            ProfileOp::Delete { done } => {
                if key.name.is_none() {
                    return done(Err(EngineError::bad_params("no se puede borrar el perfil por defecto")));
                }
                let session = self.sessions.remove(&key);
                let dir = (!key.private).then(|| self.root.as_ref().map(|r| r.join(key.name.as_deref().unwrap_or("")))).flatten();
                let finish = move || {
                    if let Some(dir) = dir.filter(|d| d.file_name().is_some()) {
                        match std::fs::remove_dir_all(&dir) {
                            Ok(()) => tracing::info!(dir = %dir.display(), "datos del perfil borrados"),
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => tracing::warn!(dir = %dir.display(), "no se pudo borrar el perfil: {e}"),
                        }
                    }
                };
                match session.and_then(|s| s.website_data_manager()) {
                    Some(m) => {
                        let ctx = glib::MainContext::default();
                        m.clear(WebsiteDataTypes::ALL, glib::TimeSpan(0), None::<&webkit6::gio::Cancellable>, move |r| {
                            ctx.invoke(move || {
                                if let Err(e) = &r {
                                    tracing::warn!("borrado de datos del perfil: {e}");
                                }
                                finish();
                            });
                        });
                        done(Ok(()));
                    }
                    None => {
                        finish();
                        done(Ok(()));
                    }
                }
            }
        }
    }
}

/// WebKit data types for a [`ClearKinds`].
pub fn data_types(k: ClearKinds) -> WebsiteDataTypes {
    let mut t = WebsiteDataTypes::empty();
    if k.cookies {
        t |= WebsiteDataTypes::COOKIES
            | WebsiteDataTypes::LOCAL_STORAGE
            | WebsiteDataTypes::SESSION_STORAGE
            | WebsiteDataTypes::INDEXEDDB_DATABASES
            | WebsiteDataTypes::SERVICE_WORKER_REGISTRATIONS
            | WebsiteDataTypes::DOM_CACHE;
    }
    if k.cache {
        t |= WebsiteDataTypes::MEMORY_CACHE | WebsiteDataTypes::DISK_CACHE | WebsiteDataTypes::OFFLINE_APPLICATION_CACHE;
    }
    if k.settings {
        t |= WebsiteDataTypes::HSTS_CACHE | WebsiteDataTypes::DEVICE_ID_HASH_SALT | WebsiteDataTypes::ITP;
    }
    // History and downloads live in Starlight's own database (cleared by the store).
    t
}

fn clear(session: &webkit6::NetworkSession, kinds: ClearKinds, range_ms: Option<(i64, i64)>, done: crate::Completion<()>) {
    let types = data_types(kinds);
    let Some(m) = session.website_data_manager().filter(|_| !types.is_empty()) else {
        return done(Ok(()));
    };
    // WebKit clears "modified within the last `timespan`"; 0 = everything.
    let timespan = match range_ms {
        Some((from, _to)) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            glib::TimeSpan(now.saturating_sub(from).max(0).saturating_mul(1000))
        }
        None => glib::TimeSpan(0),
    };
    // `clear` needs a `Send` callback: hop back to the main context for `done`.
    let ctx = glib::MainContext::default();
    let done = glib::thread_guard::ThreadGuard::new(done);
    m.clear(types, timespan, None::<&webkit6::gio::Cancellable>, move |r| {
        ctx.invoke(move || {
            let done = done.into_inner();
            done(r.map_err(|e| {
                tracing::warn!("borrado de datos: {e}");
                EngineError::new(codes::INTERNAL, "no se pudieron borrar los datos de navegación")
            }));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_kinds_map_to_webkit_types() {
        assert!(data_types(ClearKinds::default()).is_empty());
        let c = data_types(ClearKinds { cookies: true, ..Default::default() });
        assert!(c.contains(WebsiteDataTypes::COOKIES | WebsiteDataTypes::LOCAL_STORAGE));
        assert!(!c.contains(WebsiteDataTypes::DISK_CACHE));
        let k = data_types(ClearKinds { cache: true, ..Default::default() });
        assert!(k.contains(WebsiteDataTypes::DISK_CACHE));
    }
}
