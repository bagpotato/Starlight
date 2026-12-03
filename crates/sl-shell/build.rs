//! Compiles the Starlight icon into `starlight.exe` (shared helper with sl-update).

use std::env;
use std::path::PathBuf;

#[path = "../sl-update/build/icon_rc.rs"]
mod icon_rc;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    icon_rc::compile_icon(&manifest_dir, &out_dir);
}
