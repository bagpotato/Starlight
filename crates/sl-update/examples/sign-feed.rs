//! Release tool for the update feed (see `docs/release.md`).
//!
//! ```text
//! cargo run -p sl-update --example sign-feed -- keygen <dir>
//!     writes <dir>/update_private.key and <dir>/update_public.key (hex);
//!     refuses to overwrite an existing private key.
//! cargo run -p sl-update --example sign-feed -- sign <package.zip> <version> <url> <private.key> [channel] [notes]
//!     prints the signed feed.json (sha256 + size computed from the package).
//! cargo run -p sl-update --example sign-feed -- verify <feed.json> <public.key>
//! ```
//! Production keys must be generated and kept **offline**; the key in
//! `installer/keys/` is a development key only.

use std::path::Path;
use std::process::exit;

use ed25519_dalek::SigningKey;
use sl_update::{download::sha256_file, feed, hex};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("keygen") if args.len() == 2 => keygen(Path::new(&args[1])),
        Some("sign") if (5..=7).contains(&args.len()) => sign(&args),
        Some("verify") if args.len() == 3 => verify(Path::new(&args[1]), Path::new(&args[2])),
        _ => Err("uso: sign-feed keygen <dir> | sign <pkg.zip> <version> <url> <private.key> [channel] [notes] | verify <feed.json> <public.key>".into()),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        exit(1);
    }
}

type R = Result<(), String>;

fn keygen(dir: &Path) -> R {
    let private = dir.join("update_private.key");
    if private.exists() {
        return Err(format!(
            "{} ya existe; no se sobrescribe",
            private.display()
        ));
    }
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|e| e.to_string())?;
    let key = SigningKey::from_bytes(&seed);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(&private, hex::encode(&seed) + "\n").map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join("update_public.key"),
        hex::encode(key.verifying_key().as_bytes()) + "\n",
    )
    .map_err(|e| e.to_string())?;
    eprintln!(
        "claves escritas en {} (la privada NUNCA se sube al repositorio)",
        dir.display()
    );
    Ok(())
}

fn read_key<const N: usize>(p: &Path) -> Result<[u8; N], String> {
    let s = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    hex::decode::<N>(&s).ok_or_else(|| format!("{}: clave hex inválida", p.display()))
}

fn sign(a: &[String]) -> R {
    let pkg = Path::new(&a[1]);
    let size = std::fs::metadata(pkg)
        .map_err(|e| format!("{}: {e}", pkg.display()))?
        .len();
    let sha = sha256_file(pkg).map_err(|e| e.to_string())?;
    let f = feed::Feed {
        schema: feed::SCHEMA,
        product: feed::PRODUCT.into(),
        channel: a.get(5).cloned().unwrap_or_else(|| "stable".into()),
        version: a[2].clone(),
        url: a[3].clone(),
        sha256: hex::encode(&sha),
        size,
        published: None,
        notes: a.get(6).cloned(),
    };
    if sl_update::version::Version::parse(&f.version).is_none() || !feed::is_https_url(&f.url) {
        return Err("versión semver o URL https inválida".into());
    }
    let key = SigningKey::from_bytes(&read_key::<32>(Path::new(&a[4]))?);
    let signed = feed::sign(&f, &key).map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::to_string_pretty(&signed).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn verify(feed_path: &Path, pk: &Path) -> R {
    let bytes = std::fs::read(feed_path).map_err(|e| e.to_string())?;
    let f = feed::verify(&bytes, &read_key::<32>(pk)?).map_err(|e| e.to_string())?;
    println!(
        "OK: {} {} ({} bytes) {}",
        f.channel, f.version, f.size, f.url
    );
    Ok(())
}
