//! The example widgets and the `create-starlight-widget` template must pass the Rust validation,
//! and `.slw` files produced by the JS `pack` script must be readable by `read_slw`.

use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use sl_widgets::*;

fn packages() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages")
}

fn manifest(p: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

#[test]
fn example_and_template_manifests_are_valid() {
    let dir = packages();
    for rel in ["widgets-examples/tiempo/manifest.json", "widgets-examples/rss/manifest.json", "create-starlight-widget/template/manifest.json"] {
        let p = dir.join(rel);
        if !p.exists() {
            eprintln!("skipping missing {rel}");
            continue;
        }
        let m = manifest(&p);
        sl_core::validate_widget_manifest(&m).unwrap_or_else(|e| panic!("{rel}: {e}"));
        let parsed = parse_manifest(&m).unwrap_or_else(|e| panic!("{rel}: {e}"));
        assert!(parsed.permissions.iter().any(|p| p.permission == Permission::Storage), "{rel}");
    }
    let tiempo = parse_manifest(&manifest(&dir.join("widgets-examples/tiempo/manifest.json"))).unwrap();
    let net: Vec<_> = tiempo
        .permissions
        .iter()
        .filter_map(|p| match &p.permission {
            Permission::Network(h) => Some(h.clone()),
            _ => None,
        })
        .collect();
    assert!(net.iter().any(|h| h.matches("api.open-meteo.com", 443)));
}

#[test]
fn js_packed_slw_reads_and_signs() {
    for name in ["tiempo", "rss"] {
        let release = packages().join(format!("widgets-examples/{name}/release"));
        let Some(slw) = std::fs::read_dir(&release).ok().and_then(|mut d| d.next()).map(|e| e.unwrap().path()) else {
            eprintln!("skipping {name}: run `npm run pack` in packages/widgets-examples");
            continue;
        };
        let pkg = read_slw(&slw, &PackageLimits::default()).unwrap();
        // Unsigned .slw is refused even in developer mode.
        let dev = TrustPolicy { developer_mode: true, trusted_keys: vec![] };
        assert_eq!(pkg.clone().verify(&dev).unwrap_err().code(), "unsigned");
        // After signing with a trusted key it installs and serves with the CSP.
        let key = SigningKey::from_bytes(&[42; 32]);
        let mut files = pkg.files.clone();
        sign_package(&mut files, &key);
        let root = std::env::temp_dir().join(format!("sl-widgets-ex-{name}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("widgets")).unwrap();
        let signed = root.join("signed.slw");
        write_slw(&files, &signed).unwrap();
        let trust = TrustPolicy { developer_mode: false, trusted_keys: vec![key.verifying_key().to_bytes()] };
        let inst = install_from_slw(&signed, &root.join("widgets"), &trust, &PackageLimits::default()).unwrap();
        let mut res = WidgetResources::new();
        res.mount(&parse_manifest(&inst.manifest).unwrap(), &inst.path).unwrap();
        let boot = res.resolve("GET", &format!("starlight-widget://{}/", inst.id));
        assert_eq!(boot.status, 200);
        let js = res.resolve("GET", &format!("starlight-widget://{}/dist/index.js", inst.id));
        assert_eq!((js.status, js.mime), (200, "text/javascript; charset=utf-8"));
        assert_eq!(js.header("x-content-type-options"), Some("nosniff"));
        let _ = std::fs::remove_dir_all(root);
    }
}
