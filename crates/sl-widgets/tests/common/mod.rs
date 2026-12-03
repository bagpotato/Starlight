#![allow(dead_code)]
use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn tmpdir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("sl-widgets-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn manifest_json(id: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id, "name": "Test", "version": "1.0.0", "apiVersion": 1, "entry": "dist/index.js",
        "permissions": ["storage", "network:api.example.com"]
    }))
    .unwrap()
}

pub fn files(id: &str) -> BTreeMap<String, Vec<u8>> {
    let mut f = BTreeMap::new();
    f.insert("manifest.json".to_owned(), manifest_json(id));
    f.insert("dist/index.js".to_owned(), b"console.log('hi')".to_vec());
    f.insert("icon.svg".to_owned(), b"<svg/>".to_vec());
    f
}
