//! 1. Embeds the update public key as `$OUT_DIR/update_public_key.rs`
//!    (`UPDATE_PUBLIC_KEY`, included by `src/lib.rs`), on every target.
//! 2. On Windows, compiles the Starlight icon into the binaries.

use std::env;
use std::fs;
use std::path::PathBuf;

#[path = "build/icon_rc.rs"]
mod icon_rc;
#[path = "build/pubkey.rs"]
mod pubkey;

const KEY_ENV: &str = "STARLIGHT_UPDATE_PUBLIC_KEY";

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    embed_public_key(&manifest_dir, &out_dir);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        icon_rc::compile_icon(&manifest_dir, &out_dir);
    }
}

/// Key source, in order: `STARLIGHT_UPDATE_PUBLIC_KEY` (64 hex digits inline,
/// or a path to a key file), else `installer/keys/update_public.key`.
/// A malformed or all-zero key always fails the build. A missing key fails a
/// release build; a debug build gets the all-zero key (updates disabled).
fn embed_public_key(manifest_dir: &std::path::Path, out_dir: &std::path::Path) {
    println!("cargo:rerun-if-env-changed={KEY_ENV}");
    let release = env::var("PROFILE").as_deref() == Ok("release");

    let (origin, text) = match env::var(KEY_ENV) {
        Ok(v) if pubkey::looks_inline(&v) => (format!("${KEY_ENV}"), Some(v)),
        Ok(v) if !v.trim().is_empty() => {
            let path = PathBuf::from(v.trim());
            println!("cargo:rerun-if-changed={}", path.display());
            let text = fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!("{KEY_ENV}={}: no se pudo leer la clave: {e}", path.display())
            });
            (path.display().to_string(), Some(text))
        }
        _ => {
            let keys_dir = manifest_dir.join("..").join("..").join("installer").join("keys");
            let path = keys_dir.join("update_public.key");
            match fs::read_to_string(&path) {
                Ok(text) => {
                    println!("cargo:rerun-if-changed={}", path.display());
                    (path.display().to_string(), Some(text))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    // Watch the folder so creating the key later triggers a rebuild.
                    println!("cargo:rerun-if-changed={}", keys_dir.display());
                    (path.display().to_string(), None)
                }
                Err(e) => panic!("{}: no se pudo leer la clave: {e}", path.display()),
            }
        }
    };

    let key = match text {
        Some(text) => pubkey::parse_public_key(&text)
            .unwrap_or_else(|e| panic!("clave de actualizaciones inválida ({origin}): {e}")),
        None if release => panic!(
            "falta la clave pública de actualizaciones ({origin}); define {KEY_ENV} \
             o crea installer/keys/update_public.key antes de un build release"
        ),
        None => {
            println!(
                "cargo:warning=sin clave pública de actualizaciones ({origin}): \
                 las actualizaciones quedan desactivadas en este build"
            );
            [0u8; 32]
        }
    };

    let dest = out_dir.join("update_public_key.rs");
    fs::write(&dest, pubkey::render(&key))
        .unwrap_or_else(|e| panic!("No se pudo escribir {}: {e}", dest.display()));
}
