mod common;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use common::{files, tmpdir};
use ed25519_dalek::SigningKey;
use sl_widgets::package::{SIGNATURE_FILE, read_slw_from};
use sl_widgets::*;

type Files = BTreeMap<String, Vec<u8>>;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn trust(k: &SigningKey) -> TrustPolicy {
    TrustPolicy { developer_mode: false, trusted_keys: vec![k.verifying_key().to_bytes()] }
}

/// Builds a zip with raw (possibly malicious) entry names.
fn raw_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zw.start_file(*name, o).unwrap();
            zw.write_all(bytes).unwrap();
        }
        zw.finish().unwrap();
    }
    buf.into_inner()
}

fn read_bytes(bytes: Vec<u8>) -> Result<UnverifiedPackage, PackageError> {
    read_slw_from(std::io::Cursor::new(bytes), &PackageLimits::default())
}

fn signed_slw(dir: &Path, k: &SigningKey) -> std::path::PathBuf {
    let mut f = files("com.test.w");
    sign_package(&mut f, k);
    let p = dir.join("w.slw");
    write_slw(&f, &p).unwrap();
    p
}

#[test]
fn zip_slip_and_unsafe_names_are_rejected() {
    let m = common::manifest_json("com.test.w");
    let js: &[u8] = b"x";
    for evil in [
        "../evil.js",
        "dist/../../evil.js",
        "/abs.js",
        "C:/Windows/evil.js",
        "dist\\..\\evil.js",
        "dist//x.js",
        "./x.js",
        "file.js:stream",
        "dist/con.js",
        "NUL",
        "trailing.",
        "space name.js",
    ] {
        let z = raw_zip(&[("manifest.json", &m), ("dist/index.js", js), (evil, js)]);
        let err = read_bytes(z).unwrap_err();
        assert_eq!(err.code(), "invalidPackage", "{evil}: {err}");
    }
    // Case-insensitive duplicates and file/dir clashes.
    let z = raw_zip(&[("manifest.json", &m), ("dist/index.js", js), ("DIST/INDEX.JS", js)]);
    assert!(read_bytes(z).is_err());
    let z = raw_zip(&[("manifest.json", &m), ("dist", js), ("dist/index.js", js)]);
    assert!(read_bytes(z).is_err());
    // Sanity: the clean archive reads.
    let z = raw_zip(&[("manifest.json", &m), ("dist/index.js", js)]);
    assert!(read_bytes(z).is_ok());
}

#[test]
fn symlink_entries_are_rejected() {
    let m = common::manifest_json("com.test.w");
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default();
        zw.start_file("manifest.json", o).unwrap();
        zw.write_all(&m).unwrap();
        zw.start_file("dist/index.js", o).unwrap();
        zw.write_all(b"x").unwrap();
        zw.add_symlink("dist/link.js", "../../../../Windows/win.ini", o).unwrap();
        zw.finish().unwrap();
    }
    let err = read_bytes(buf.into_inner()).unwrap_err();
    assert!(err.to_string().contains("symlink"), "{err}");
}

#[test]
fn size_limits() {
    let m = common::manifest_json("com.test.w");
    let limits = PackageLimits { max_file_bytes: 1024, max_files: 3, ..Default::default() };
    let big = vec![b'a'; 2048];
    let z = raw_zip(&[("manifest.json", &m), ("dist/index.js", &big)]);
    let err = read_slw_from(std::io::Cursor::new(z), &limits).unwrap_err();
    assert_eq!(err.code(), "tooLarge");
    let z = raw_zip(&[("manifest.json", &m), ("dist/index.js", b"x"), ("a", b"x"), ("b", b"x")]);
    assert_eq!(read_slw_from(std::io::Cursor::new(z), &limits).unwrap_err().code(), "tooLarge");
    // Zip bomb: 4 MiB of zeros compresses ~1000:1.
    let bomb = vec![0u8; 4 * 1024 * 1024];
    let z = raw_zip(&[("manifest.json", &m), ("dist/index.js", b"x"), ("bomb.bin", &bomb)]);
    assert_eq!(read_bytes(z).unwrap_err().code(), "tooLarge");
    let total = PackageLimits { max_total_bytes: 100, ..Default::default() };
    let z = raw_zip(&[("manifest.json", &m), ("dist/index.js", &[b'x'; 90])]);
    assert_eq!(read_slw_from(std::io::Cursor::new(z), &total).unwrap_err().code(), "tooLarge");
    // Archive file size limit.
    let dir = tmpdir("arch");
    let p = dir.join("big.slw");
    std::fs::write(&p, vec![0u8; 2048]).unwrap();
    let l = PackageLimits { max_archive_bytes: 1024, ..Default::default() };
    assert_eq!(read_slw(&p, &l).unwrap_err().code(), "tooLarge");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn manifest_must_be_valid_and_reference_existing_files() {
    let z = raw_zip(&[("dist/index.js", b"x")]);
    assert!(read_bytes(z).unwrap_err().to_string().contains("manifest.json"));
    let m = common::manifest_json("com.test.w");
    let z = raw_zip(&[("manifest.json", &m)]);
    assert!(read_bytes(z).unwrap_err().to_string().contains("missing file"));
    let bad = br#"{"id":"../x","name":"a","version":"1","apiVersion":1}"#;
    assert!(read_bytes(raw_zip(&[("manifest.json", bad)])).is_err());
}

#[test]
fn signature_roundtrip_and_tamper() {
    let dir = tmpdir("sig");
    let k = key(7);
    let p = signed_slw(&dir, &k);
    let v = read_slw(&p, &PackageLimits::default()).unwrap().verify(&trust(&k)).unwrap();
    assert_eq!(v.signer, Some(k.verifying_key().to_bytes()));

    // Untrusted signer.
    let err = read_slw(&p, &PackageLimits::default()).unwrap().verify(&trust(&key(8))).unwrap_err();
    assert_eq!(err.code(), "untrustedSigner");

    let tampered = |mutate: &dyn Fn(&mut Files)| {
        let mut f = files("com.test.w");
        sign_package(&mut f, &k);
        mutate(&mut f);
        let q = dir.join("t.slw");
        write_slw(&f, &q).unwrap();
        read_slw(&q, &PackageLimits::default()).unwrap().verify(&trust(&k))
    };
    // One byte changed in a file.
    let e = tampered(&|f| f.get_mut("dist/index.js").unwrap()[0] ^= 1).unwrap_err();
    assert_eq!(e.code(), "badSignature");
    // Manifest changed (e.g. extra permission).
    let e = tampered(&|f| {
        let mut m: serde_json::Value = serde_json::from_slice(&f["manifest.json"]).unwrap();
        m["permissions"].as_array_mut().unwrap().push("history".into());
        f.insert("manifest.json".into(), serde_json::to_vec(&m).unwrap());
    })
    .unwrap_err();
    assert_eq!(e.code(), "badSignature");
    // File added / removed / renamed.
    assert_eq!(tampered(&|f| { f.insert("extra.js".into(), b"evil".to_vec()); }).unwrap_err().code(), "badSignature");
    assert_eq!(tampered(&|f| { f.remove("icon.svg"); }).unwrap_err().code(), "badSignature");
    assert_eq!(
        tampered(&|f| {
            let b = f.remove("icon.svg").unwrap();
            f.insert("icon2.svg".into(), b);
        })
        .unwrap_err()
        .code(),
        "badSignature"
    );
    // Signature replaced by garbage / signed by another key but claiming ours.
    assert_eq!(tampered(&|f| { f.insert(SIGNATURE_FILE.into(), b"{}".to_vec()); }).unwrap_err().code(), "badSignature");
    let e = tampered(&|f| {
        let mut other = files("com.test.w");
        sign_package(&mut other, &key(9));
        let mut sig: serde_json::Value = serde_json::from_slice(&other[SIGNATURE_FILE]).unwrap();
        let ours: serde_json::Value = serde_json::from_slice(&f[SIGNATURE_FILE]).unwrap();
        sig["publicKey"] = ours["publicKey"].clone();
        f.insert(SIGNATURE_FILE.into(), serde_json::to_vec(&sig).unwrap());
    })
    .unwrap_err();
    assert_eq!(e.code(), "badSignature");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unsigned_only_from_folder_in_developer_mode() {
    let dir = tmpdir("unsigned");
    let f = files("com.test.w");
    let slw = dir.join("u.slw");
    write_slw(&f, &slw).unwrap();
    let dev = TrustPolicy { developer_mode: true, trusted_keys: vec![] };
    // .slw: never unsigned, even in developer mode.
    assert_eq!(read_slw(&slw, &PackageLimits::default()).unwrap().verify(&dev).unwrap_err().code(), "unsigned");

    let src = dir.join("src");
    for (rel, bytes) in &f {
        let p = src.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    let pkg = read_folder(&src, &PackageLimits::default()).unwrap();
    assert_eq!(pkg.clone().verify(&TrustPolicy::default()).unwrap_err().code(), "unsigned");
    let v = pkg.verify(&dev).unwrap();
    assert!(v.signer.is_none());

    // Folders with unsafe names are rejected.
    std::fs::write(src.join("bad name.js"), b"x").unwrap();
    assert!(read_folder(&src, &PackageLimits::default()).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn install_under_root_and_upgrade_and_store() {
    let dir = tmpdir("install");
    let root = dir.join("widgets");
    std::fs::create_dir_all(&root).unwrap();
    let k = key(3);
    let slw = signed_slw(&dir, &k);
    let inst = install_from_slw(&slw, &root, &trust(&k), &PackageLimits::default()).unwrap();
    assert_eq!(inst.id, "com.test.w");
    assert!(inst.path.join("dist").join("index.js").is_file());
    assert!(inst.path.join(SIGNATURE_FILE).is_file());
    assert!(inst.path.starts_with(root.canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\")));

    // Upgrade replaces contents (old files vanish) and leaves no staging dirs.
    let mut f = files("com.test.w");
    f.remove("icon.svg");
    sign_package(&mut f, &k);
    let slw2 = dir.join("w2.slw");
    write_slw(&f, &slw2).unwrap();
    let inst2 = install_from_slw(&slw2, &root, &trust(&k), &PackageLimits::default()).unwrap();
    assert!(!inst2.path.join("icon.svg").exists());
    let names: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, vec![std::ffi::OsString::from("com.test.w")]);

    // The installed path is accepted by sl-core's install_in.
    let store = sl_core::Store::open_in_memory().unwrap();
    let rec = store.widget_packages().install_in(&inst2.manifest, inst2.path.to_str().unwrap(), &root).unwrap();
    assert_eq!(rec.id, "com.test.w");

    // Re-verify the installed folder (signed folder, no developer mode needed).
    read_folder(&inst2.path, &PackageLimits::default()).unwrap().verify(&trust(&k)).unwrap();

    // Tampered package: nothing is written.
    let mut bad = files("com.other");
    sign_package(&mut bad, &k);
    bad.get_mut("dist/index.js").unwrap().push(b'!');
    let slw3 = dir.join("bad.slw");
    write_slw(&bad, &slw3).unwrap();
    assert!(install_from_slw(&slw3, &root, &trust(&k), &PackageLimits::default()).is_err());
    assert!(!root.join("com.other").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn signer_pinning_on_upgrade() {
    let (a, b) = (key(7).verifying_key().to_bytes(), key(8).verifying_key().to_bytes());
    // Fresh install or replacing an unsigned developer folder: anything goes.
    assert!(check_signer_pin(None, Some(a)).is_ok());
    assert!(check_signer_pin(None, None).is_ok());
    // Same key: ok. Another key or no signature over a signed install: refused.
    assert!(check_signer_pin(Some(a), Some(a)).is_ok());
    assert_eq!(check_signer_pin(Some(a), Some(b)).unwrap_err().code(), "signerMismatch");
    assert_eq!(check_signer_pin(Some(a), None).unwrap_err().code(), "signerMismatch");
}
