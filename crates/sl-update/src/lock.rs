//! Cross-process lock for the install layout (`Local\Starlight.UpdateLayout.*`).
//!
//! The launcher (`apply_pending`, `rollback`, `prune`) and the background
//! updater (`stage_zip`, `prune`) run in different processes and must not
//! interleave: e.g. `prune` deleting a freshly unpacked `app-<v>` before
//! `next` points at it, or two `apply_pending` rotating pointers at once.
//! A Win32 named mutex serializes them; it is released when the guard drops
//! or, if the holder crashes, reported as abandoned and taken over.

use std::marker::PhantomData;
use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::HSTRING;

use crate::UpdateError;

/// How long layout operations wait for another process holding the lock.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(20);

/// Mutex name for an install root: per-session (`Local\`), one per install
/// folder (case-insensitive FNV-1a of the path) so side-by-side installs and
/// tests in temp folders do not contend.
pub fn mutex_name(root: &Path) -> String {
    let s = root.to_string_lossy().replace('/', "\\");
    let s = s.trim_end_matches('\\').to_lowercase();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("Local\\Starlight.UpdateLayout.{h:016x}")
}

/// Held named mutex. Win32 mutexes are owned by a thread, so the guard is
/// `!Send` and is released on the thread that acquired it. Re-acquiring on
/// the same thread nests (recursive ownership).
pub struct LayoutLock {
    handle: HANDLE,
    _not_send: PhantomData<*const ()>,
}

impl LayoutLock {
    pub fn acquire(root: &Path, wait: Duration) -> Result<Self, UpdateError> {
        let name = HSTRING::from(mutex_name(root));
        let handle = unsafe { CreateMutexW(None, false, &name) }
            .map_err(|e| UpdateError::Stage(format!("no se pudo crear el bloqueo: {e}")))?;
        let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX - 1);
        let r = unsafe { WaitForSingleObject(handle, ms) };
        if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
            if r == WAIT_ABANDONED {
                tracing::warn!("bloqueo de instalación abandonado por otro proceso; se recupera");
            }
            return Ok(Self {
                handle,
                _not_send: PhantomData,
            });
        }
        unsafe {
            let _ = CloseHandle(handle);
        }
        Err(UpdateError::Stage(
            "otra instancia de Starlight está actualizando la instalación".into(),
        ))
    }
}

impl Drop for LayoutLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.handle);
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_is_stable_per_root_and_case_insensitive() {
        let a = mutex_name(Path::new(r"C:\Users\x\AppData\Local\Programs\Starlight"));
        let b = mutex_name(Path::new(r"c:\users\X\appdata\local\programs\starlight\"));
        let c = mutex_name(Path::new(r"C:\Other"));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("Local\\Starlight.UpdateLayout."));
    }

    #[test]
    fn lock_excludes_other_threads_until_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let held = LayoutLock::acquire(&root, DEFAULT_WAIT).unwrap();
        // Same thread: recursive, does not deadlock.
        drop(LayoutLock::acquire(&root, Duration::from_millis(10)).unwrap());

        let r2 = root.clone();
        let blocked = std::thread::spawn(move || {
            LayoutLock::acquire(&r2, Duration::from_millis(50)).is_err()
        })
        .join()
        .unwrap();
        assert!(blocked, "another thread must not get the lock while held");

        drop(held);
        let r3 = root.clone();
        let ok = std::thread::spawn(move || LayoutLock::acquire(&r3, DEFAULT_WAIT).is_ok())
            .join()
            .unwrap();
        assert!(ok);
    }
}
