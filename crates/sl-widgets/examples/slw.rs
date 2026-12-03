//! Developer tool for `.slw` packages.
//!
//! ```text
//! cargo run -p sl-widgets --example slw -- keygen <key-file>          # 32-byte ed25519 seed (keep secret)
//! cargo run -p sl-widgets --example slw -- pubkey <key-file>          # base64 public key (give to the host)
//! cargo run -p sl-widgets --example slw -- sign <key-file> <in.slw> <out.slw>
//! cargo run -p sl-widgets --example slw -- inspect <pkg.slw|folder> [pubkey-b64]
//! ```

use std::path::Path;
use std::process::ExitCode;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::SigningKey;
use sl_widgets::{PackageLimits, TrustPolicy, read_folder, read_slw, sign_package, write_slw};

fn load_key(p: &str) -> Result<SigningKey, String> {
    let bytes = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
    let seed: [u8; 32] = bytes.try_into().map_err(|_| "key file must be exactly 32 bytes".to_owned())?;
    Ok(SigningKey::from_bytes(&seed))
}

fn run(args: &[String]) -> Result<(), String> {
    let limits = PackageLimits::default();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keygen", out] => {
            if Path::new(out).exists() {
                return Err(format!("{out} already exists"));
            }
            let mut seed = [0u8; 32];
            getrandom::getrandom(&mut seed).map_err(|e| e.to_string())?;
            std::fs::write(out, seed).map_err(|e| e.to_string())?;
            println!("{}", B64.encode(SigningKey::from_bytes(&seed).verifying_key().as_bytes()));
            Ok(())
        }
        ["pubkey", key] => {
            println!("{}", B64.encode(load_key(key)?.verifying_key().as_bytes()));
            Ok(())
        }
        ["sign", key, input, out] => {
            let key = load_key(key)?;
            let pkg = read_slw(Path::new(input), &limits).map_err(|e| e.to_string())?;
            let mut files = pkg.files;
            let digest = sign_package(&mut files, &key);
            write_slw(&files, Path::new(out)).map_err(|e| e.to_string())?;
            println!("signed {} {} digest {}", pkg.manifest.id(), pkg.manifest.manifest.version, hex(&digest));
            Ok(())
        }
        ["inspect", path, rest @ ..] => {
            let p = Path::new(path);
            let pkg = if p.is_dir() { read_folder(p, &limits) } else { read_slw(p, &limits) }.map_err(|e| e.to_string())?;
            println!("id: {}\nversion: {}\nfiles: {}", pkg.manifest.id(), pkg.manifest.manifest.version, pkg.files.len());
            for perm in &pkg.manifest.permissions {
                println!("  permission: {}{}", perm.permission, if perm.optional { "?" } else { "" });
            }
            let trusted_keys = match rest {
                [k] => vec![B64.decode(k).ok().and_then(|v| v.try_into().ok()).ok_or("bad public key")?],
                _ => vec![],
            };
            match pkg.verify(&TrustPolicy { developer_mode: false, trusted_keys }) {
                Ok(v) => println!("signature: OK ({})", hex(&v.digest)),
                Err(e) => println!("signature: {} ({e})", e.code()),
            }
            Ok(())
        }
        _ => Err("usage: slw keygen <key> | pubkey <key> | sign <key> <in.slw> <out.slw> | inspect <pkg> [pubkey]".into()),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
