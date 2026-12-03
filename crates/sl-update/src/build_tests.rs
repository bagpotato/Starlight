//! Tests for the build-script helpers (`build/*.rs`) and the embedded key (C1).

#[path = "../build/pubkey.rs"]
mod pubkey;
#[allow(dead_code)]
#[path = "../build/icon_rc.rs"]
mod icon_rc;

const DEV_KEY: &str = "5aab7409f8d8af36e42523184191aa809f5f97252060c96f6b820344b26085c8";

#[test]
fn public_key_parsing_is_strict() {
    let k = pubkey::parse_public_key(DEV_KEY).unwrap();
    assert_eq!(k[0], 0x5a);
    assert_eq!(k[31], 0xc8);
    // Whitespace, CRLF, BOM and upper case are tolerated.
    assert_eq!(pubkey::parse_public_key(&format!("\u{feff}  {}\r\n", DEV_KEY.to_uppercase())).unwrap(), k);
    // Wrong length, non-hex, embedded junk, all zeros: rejected.
    assert!(pubkey::parse_public_key(&DEV_KEY[..62]).is_err());
    assert!(pubkey::parse_public_key(&format!("{DEV_KEY}00")).is_err());
    assert!(pubkey::parse_public_key(&DEV_KEY.replace('5', "g")).is_err());
    assert!(pubkey::parse_public_key(&format!("{} {}", &DEV_KEY[..32], &DEV_KEY[32..])).is_err());
    assert!(pubkey::parse_public_key(&"0".repeat(64)).is_err());
    assert!(pubkey::parse_public_key("+0".repeat(32).as_str()).is_err());
    assert!(pubkey::parse_public_key("").is_err());
}

#[test]
fn inline_env_value_detection() {
    assert!(pubkey::looks_inline(DEV_KEY));
    assert!(!pubkey::looks_inline(r"C:\keys\update_public.key"));
}

#[test]
fn rendered_key_roundtrips() {
    let k = pubkey::parse_public_key(DEV_KEY).unwrap();
    let src = pubkey::render(&k);
    assert!(src.starts_with("pub const UPDATE_PUBLIC_KEY: [u8; 32] = [0x5a, 0xab,"));
    assert!(src.trim_end().ends_with("0xc8];"));
}

/// The key compiled into this build is the one in `installer/keys/` (unless the
/// build overrode it): rotating the file must change the binary.
#[test]
fn embedded_key_matches_installer_key_file() {
    if option_env!("STARLIGHT_UPDATE_PUBLIC_KEY").is_some() {
        return;
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../installer/keys/update_public.key");
    match std::fs::read_to_string(&path) {
        Ok(text) => assert_eq!(pubkey::parse_public_key(&text).unwrap(), crate::UPDATE_PUBLIC_KEY),
        Err(_) => assert_eq!(crate::UPDATE_PUBLIC_KEY, [0u8; 32]),
    }
}

#[test]
fn rc_path_literal_handles_verbatim_and_unc() {
    assert_eq!(icon_rc::rc_path_literal(r"\\?\C:\a b\x.ico"), "C:/a b/x.ico");
    assert_eq!(icon_rc::rc_path_literal(r"\\?\UNC\srv\share\x.ico"), "//srv/share/x.ico");
    assert_eq!(icon_rc::rc_path_literal(r#"C:\q"x.ico"#), r#"C:/q\"x.ico"#);
}

#[test]
fn rc_arch_follows_host() {
    assert_eq!(icon_rc::kit_arch_dirs("x86_64-pc-windows-msvc")[0], "x64");
    assert_eq!(icon_rc::kit_arch_dirs("aarch64-pc-windows-msvc")[0], "arm64");
    assert_eq!(icon_rc::kit_arch_dirs("i686-pc-windows-msvc"), &["x86"]);
}
