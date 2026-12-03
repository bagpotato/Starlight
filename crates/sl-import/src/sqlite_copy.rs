//! Safe read-only SQLite access via temporary file copy (including WAL/SHM sidecars).

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::error::Result;

/// A read-only SQLite connection backed by a temporary copy of the source database and its
/// `-wal` / `-shm` sidecar files.
///
/// The original source files are never opened by SQLite or modified.
pub struct TempSqliteCopy {
    _dir: tempfile::TempDir,
    conn: Connection,
}

fn copy_bounded(src: &Path, dst: &Path, max_bytes: u64) -> io::Result<()> {
    let file = crate::open_regular_bounded(src, max_bytes)?;
    let mut out = File::create(dst)?;
    let copied = io::copy(&mut file.take(max_bytes + 1), &mut out)?;
    if copied > max_bytes {
        drop(out);
        let _ = std::fs::remove_file(dst);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("file exceeds {max_bytes} byte limit"),
        ));
    }
    Ok(())
}

impl TempSqliteCopy {
    /// Copies `src` (and optional `-wal` / `-shm` sidecars) into a fresh temporary directory and
    /// opens the copy read-only.
    pub fn open_readonly(src: &Path) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let dst = dir.path().join("source.sqlite");
        copy_bounded(src, &dst, crate::MAX_SQLITE_BYTES)?;

        let mut has_wal = false;
        let mut has_shm = false;
        for (suffix, flag) in [("-wal", &mut has_wal), ("-shm", &mut has_shm)] {
            let sidecar_src = append_suffix(src, suffix);
            let sidecar_dst = dir.path().join(format!("source.sqlite{suffix}"));
            match copy_bounded(&sidecar_src, &sidecar_dst, crate::MAX_SQLITE_BYTES) {
                Ok(()) => *flag = true,
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                // Windows SQLite holds mandatory byte-range locks on `-shm` (ERROR_LOCK_VIOLATION = 33)
                // while another process has the WAL DB open. SQLite can rebuild `-shm` from `-wal`
                // on our temporary copy below.
                Err(err) if suffix == "-shm" && err.raw_os_error() == Some(33) => {
                    let _ = std::fs::remove_file(&sidecar_dst);
                }
                Err(err) => return Err(err.into()),
            }
        }

        // If a `-wal` sidecar was copied without its `-shm` index (e.g. locked by a live browser),
        // briefly open our temporary copy read-write to replay/index the WAL before opening read-only.
        if has_wal && !has_shm {
            let rw = Connection::open_with_flags(
                &dst,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            let _ = rw.pragma_update(None, "wal_checkpoint", "TRUNCATE");
        }

        let conn = Connection::open_with_flags(
            &dst,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Ok(Self { _dir: dir, conn })
    }

    /// Returns the read-only SQLite connection to the temporary copy.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = OsString::from(path.as_os_str());
    os.push(suffix);
    PathBuf::from(os)
}
