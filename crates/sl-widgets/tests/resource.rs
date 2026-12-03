mod common;

use common::tmpdir;
use serde_json::json;
use sl_widgets::resource::{mime_for, parse_widget_uri};
use sl_widgets::*;

fn setup(entry: &str) -> (std::path::PathBuf, WidgetResources) {
    let dir = tmpdir("res");
    let pkg = dir.join("com.test.w");
    std::fs::create_dir_all(pkg.join("dist")).unwrap();
    std::fs::write(pkg.join("dist/index.js"), b"export {}").unwrap();
    std::fs::write(pkg.join("page.html"), b"<p>hi</p>").unwrap();
    std::fs::write(pkg.join("style.css"), b"p{}").unwrap();
    std::fs::write(pkg.join("data.bin"), b"\x00\x01").unwrap();
    std::fs::write(dir.join("secret.txt"), b"secret").unwrap();
    let m = parse_manifest(&json!({"id":"com.test.w","name":"T","version":"1","apiVersion":1,"entry":entry})).unwrap();
    let mut r = WidgetResources::new();
    r.mount(&m, &pkg).unwrap();
    (dir, r)
}

fn assert_mandatory_headers(resp: &WidgetResponse) {
    assert_eq!(
        resp.header("content-security-policy"),
        Some(
            "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
connect-src 'none'; frame-ancestors starlight://app"
        )
    );
    assert_eq!(resp.header("x-content-type-options"), Some("nosniff"));
    assert!(resp.header("content-type").is_some());
}

#[test]
fn serves_files_with_csp_and_mime() {
    let (dir, r) = setup("dist/index.js");
    let js = r.resolve("GET", "starlight-widget://com.test.w/dist/index.js");
    assert_eq!(js.status, 200);
    assert_eq!(js.body, b"export {}");
    assert_eq!(js.mime, "text/javascript; charset=utf-8");
    assert_mandatory_headers(&js);
    assert_eq!(r.resolve("GET", "starlight-widget://com.test.w/style.css?v=2#x").mime, "text/css; charset=utf-8");
    assert_eq!(r.resolve("GET", "starlight-widget://com.test.w/data.bin").mime, "application/octet-stream");
    assert_eq!(mime_for("a.SVG"), "image/svg+xml");
    // Bootstrap document loads the entry as a classic deferred script (a no-cors request:
    // WebView2 rejects CORS-mode requests from the opaque-origin frame to a custom scheme),
    // no inline script.
    let boot = r.resolve("GET", "starlight-widget://com.test.w/");
    assert_eq!(boot.status, 200);
    let html = String::from_utf8(boot.body.clone()).unwrap();
    assert!(html.contains(r#"<script defer src="/dist/index.js"></script>"#));
    assert_eq!(html.matches("<script").count(), 1);
    assert_mandatory_headers(&boot);
    // Chromium may lowercase the authority.
    assert_eq!(r.resolve("GET", "STARLIGHT-WIDGET://COM.TEST.W/dist/index.js").status, 200);
    // HEAD: headers, no body. Other methods refused.
    let head = r.resolve("HEAD", "starlight-widget://com.test.w/dist/index.js");
    assert!(head.body.is_empty() && head.status == 200);
    let post = r.resolve("POST", "starlight-widget://com.test.w/dist/index.js");
    assert_eq!(post.status, 405);
    assert_mandatory_headers(&post);
    assert!(boot.headers_string().contains("X-Content-Type-Options: nosniff\r\n"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn html_entry_is_served_at_root() {
    let (dir, r) = setup("page.html");
    let boot = r.resolve("GET", "starlight-widget://com.test.w/");
    assert_eq!(boot.body, b"<p>hi</p>");
    assert_mandatory_headers(&boot);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn traversal_and_unknown_are_refused_with_headers() {
    let (dir, r) = setup("dist/index.js");
    for uri in [
        "starlight-widget://com.test.w/../secret.txt",
        "starlight-widget://com.test.w/dist/../../secret.txt",
        "starlight-widget://com.test.w/%2e%2e/secret.txt",
        "starlight-widget://com.test.w/..%2fsecret.txt",
        "starlight-widget://com.test.w/dist\\..\\..\\secret.txt",
        "starlight-widget://com.test.w//secret.txt",
        "starlight-widget://com.test.w/C:/Windows/win.ini",
        "starlight-widget://com.test.w/dist/index.js::$DATA",
        "starlight-widget://com.test.w/NUL",
        "starlight-widget://../secret.txt",
        "starlight-widget://user@com.test.w/dist/index.js",
        "starlight-widget://com.test.w:80/dist/index.js",
        "https://com.test.w/dist/index.js",
    ] {
        let resp = r.resolve("GET", uri);
        assert!(resp.status == 400 || resp.status == 404, "{uri} -> {}", resp.status);
        assert_ne!(resp.body, b"secret");
        assert_mandatory_headers(&resp);
    }
    assert_eq!(r.resolve("GET", "starlight-widget://com.other/dist/index.js").status, 404);
    assert_eq!(r.resolve("GET", "starlight-widget://com.test.w/missing.js").status, 404);
    assert_eq!(r.resolve("GET", "starlight-widget://com.test.w/dist").status, 404, "directory");
    assert!(parse_widget_uri("starlight-widget://com.test.w").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn symlink_planted_after_install_is_not_followed() {
    let (dir, r) = setup("dist/index.js");
    std::os::unix::fs::symlink(dir.join("secret.txt"), dir.join("com.test.w/leak.txt")).unwrap();
    assert_eq!(r.resolve("GET", "starlight-widget://com.test.w/leak.txt").status, 404);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unmount_and_case_collisions() {
    let (dir, mut r) = setup("dist/index.js");
    let other = parse_manifest(&json!({"id":"COM.TEST.W","name":"T","version":"1","apiVersion":1,"entry":"dist/index.js"})).unwrap();
    assert!(r.mount(&other, &dir.join("com.test.w")).is_err());
    r.unmount("com.test.w");
    assert_eq!(r.resolve("GET", "starlight-widget://com.test.w/dist/index.js").status, 404);
    let _ = std::fs::remove_dir_all(dir);
}
