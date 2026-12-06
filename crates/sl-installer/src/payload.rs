//! Self-extracting archive footer reader & safe payload extractor.
//!
//! Layout when bundled by `installer/build.ps1`:
//!   [exe_bytes][zip_bytes][zip_len: u64 LE][magic: b"SLINST01"]

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, bail};
use zip::ZipArchive;

pub const MAGIC: &[u8; 8] = b"SLINST01";
const FOOTER_SIZE: u64 = 16; // 8-byte u64 LE + 8-byte MAGIC

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedPayload {
    pub exe_size: u64,
    pub zip_offset: u64,
    pub zip_len: u64,
}

/// Checks whether `file` ends with `[zip_len: u64 LE][SLINST01]`.
pub fn locate_payload(file: &mut File) -> anyhow::Result<Option<EmbeddedPayload>> {
    let total = file.metadata()?.len();
    if total < FOOTER_SIZE {
        return Ok(None);
    }

    file.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))?;
    let mut footer = [0u8; 16];
    file.read_exact(&mut footer)?;

    if &footer[8..16] != MAGIC {
        return Ok(None);
    }

    let zip_len = u64::from_le_bytes(footer[..8].try_into().expect("slice len 8"));
    if zip_len == 0 || zip_len > total - FOOTER_SIZE {
        bail!("Tamaño de payload incrustado inválido ({zip_len} bytes)");
    }

    let zip_offset = total - FOOTER_SIZE - zip_len;
    Ok(Some(EmbeddedPayload {
        exe_size: zip_offset,
        zip_offset,
        zip_len,
    }))
}

/// Convenience helper for path-based check.
pub fn has_embedded_payload(exe_path: &Path) -> bool {
    let Ok(mut file) = File::open(exe_path) else {
        return false;
    };
    matches!(locate_payload(&mut file), Ok(Some(_)))
}

/// Rejects path traversal (`..`), absolute roots, drive letters, NULs, and empty names.
pub fn safe_rel_path(entry_name: &str) -> anyhow::Result<PathBuf> {
    if entry_name.is_empty() || entry_name.contains('\0') {
        bail!("Nombre de entrada inválido en el paquete");
    }
    let normalized = entry_name.replace('\\', "/");
    if normalized.starts_with('/') {
        bail!("Ruta absoluta no permitida: {entry_name}");
    }
    let mut rel = PathBuf::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." || segment.contains(':') {
            bail!("Ruta insegura en el paquete: {entry_name}");
        }
        rel.push(segment);
    }
    if rel.as_os_str().is_empty() {
        bail!("Entrada vacía en el paquete: {entry_name}");
    }
    for comp in rel.components() {
        if !matches!(comp, Component::Normal(_)) {
            bail!("Componente de ruta no permitido: {entry_name}");
        }
    }
    Ok(rel)
}

/// Extracts the embedded ZIP archive from `exe_path` into `dest_dir`.
/// Reports `(percent [0..=72], current_stage)` to `on_progress`.
pub fn extract_payload<F>(exe_path: &Path, dest_dir: &Path, mut on_progress: F) -> anyhow::Result<usize>
where
    F: FnMut(u8, &str),
{
    let mut file = File::open(exe_path)
        .with_context(|| format!("No se pudo abrir {}", exe_path.display()))?;
    let payload = locate_payload(&mut file)?
        .ok_or_else(|| anyhow::anyhow!("Este ejecutable no contiene el paquete de instalación de Starlight"))?;

    file.seek(SeekFrom::Start(payload.zip_offset))?;
    let reader = io::BufReader::new(file.take(payload.zip_len));
    let mut archive = ZipArchive::new(reader).context("El paquete ZIP incrustado está dañado")?;
    let total_entries = archive.len();

    fs::create_dir_all(dest_dir)
        .with_context(|| format!("No se pudo crear {}", dest_dir.display()))?;

    let mut extracted = 0usize;
    for i in 0..total_entries {
        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name().to_owned();
        let rel = safe_rel_path(&raw_name)?;
        let target = dest_dir.join(&rel);

        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)
                .with_context(|| format!("No se pudo escribir {}", target.display()))?;
            io::copy(&mut entry, &mut out)?;
            extracted += 1;
        }

        if total_entries > 0 {
            let pct = (((i + 1) * 72) / total_entries).min(72) as u8;
            let short = rel
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| raw_name.clone());
            on_progress(pct, &format!("Instalando {short}…"));
        }
    }

    Ok(extracted)
}

/// Writes `Uninstall.exe` by slicing only the executable prefix `[0..exe_size]`
/// so the installed uninstaller stays compact without carrying the ZIP payload.
pub fn write_stripped_uninstaller(src_exe: &Path, dst_exe: &Path) -> anyhow::Result<()> {
    let mut src = File::open(src_exe)
        .with_context(|| format!("No se pudo leer {}", src_exe.display()))?;
    let copy_len = match locate_payload(&mut src)? {
        Some(p) => p.exe_size,
        None => src.metadata()?.len(),
    };

    if let Some(parent) = dst_exe.parent() {
        fs::create_dir_all(parent)?;
    }
    src.seek(SeekFrom::Start(0))?;
    let mut dst = File::create(dst_exe)
        .with_context(|| format!("No se pudo crear {}", dst_exe.display()))?;
    io::copy(&mut src.take(copy_len), &mut dst)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    fn make_bundle(dir: &Path, entries: &[(&str, &[u8])]) -> (PathBuf, Vec<u8>) {
        let exe_stub = b"MZ-FAKE-STUB-BINARY-0123456789".to_vec();
        let mut zip_buf = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(io::Cursor::new(&mut zip_buf));
            let opts = SimpleFileOptions::default();
            for (name, data) in entries {
                zw.start_file(name, opts).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        let bundle_path = dir.join("bundle.exe");
        let mut out = File::create(&bundle_path).unwrap();
        out.write_all(&exe_stub).unwrap();
        out.write_all(&zip_buf).unwrap();
        out.write_all(&(zip_buf.len() as u64).to_le_bytes()).unwrap();
        out.write_all(MAGIC).unwrap();
        (bundle_path, exe_stub)
    }

    #[test]
    fn locates_extracts_and_strips_embedded_payload() {
        let dir = tempdir().unwrap();
        let (bundle, stub) = make_bundle(
            dir.path(),
            &[
                ("Starlight.exe", b"launcher-bytes"),
                ("current", b"0.1.0"),
                ("app-0.1.0/ui/dist/base.html", b"<!doctype html>"),
            ],
        );

        let mut f = File::open(&bundle).unwrap();
        let meta = locate_payload(&mut f).unwrap().unwrap();
        assert_eq!(meta.exe_size, stub.len() as u64);

        let install_dir = dir.path().join("install");
        let mut last_pct = 0u8;
        let count = extract_payload(&bundle, &install_dir, |pct, _| {
            last_pct = pct;
        })
        .unwrap();
        assert_eq!(count, 3);
        assert_eq!(last_pct, 72);
        assert_eq!(fs::read(install_dir.join("Starlight.exe")).unwrap(), b"launcher-bytes");
        assert_eq!(fs::read_to_string(install_dir.join("current")).unwrap(), "0.1.0");
        assert_eq!(
            fs::read_to_string(install_dir.join("app-0.1.0/ui/dist/base.html")).unwrap(),
            "<!doctype html>"
        );

        let uninst = install_dir.join("Uninstall.exe");
        write_stripped_uninstaller(&bundle, &uninst).unwrap();
        assert_eq!(fs::read(&uninst).unwrap(), stub);
        assert!(!has_embedded_payload(&uninst));
    }

    #[test]
    fn rejects_corrupt_footer_and_unsafe_paths() {
        let dir = tempdir().unwrap();
        let bad = dir.path().join("bad.exe");
        let mut f = File::create(&bad).unwrap();
        f.write_all(b"MZ-STUB").unwrap();
        f.write_all(&999_999u64.to_le_bytes()).unwrap();
        f.write_all(MAGIC).unwrap();
        drop(f);

        let mut opened = File::open(&bad).unwrap();
        assert!(locate_payload(&mut opened).is_err());

        for bad_path in ["../evil.txt", "/abs.txt", "C:\\win.txt", "a/../b", ""] {
            assert!(safe_rel_path(bad_path).is_err(), "should reject {bad_path}");
        }
    }
}
