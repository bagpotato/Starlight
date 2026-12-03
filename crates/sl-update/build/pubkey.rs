//! Strict parsing of the embedded update public key.
//!
//! Shared by `build.rs` (which writes `$OUT_DIR/update_public_key.rs`) and by
//! the crate's unit tests (`#[path]` include), so the rules are tested once.

/// Parses the text of `update_public.key` (or an inline value of
/// `STARLIGHT_UPDATE_PUBLIC_KEY`): exactly 64 hex digits (one Ed25519 public
/// key, 32 bytes), optionally surrounded by ASCII whitespace / a UTF-8 BOM.
/// Anything else, and the all-zero key, is rejected.
pub fn parse_public_key(text: &str) -> Result<[u8; 32], String> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let t = t.trim_matches(|c: char| c.is_ascii_whitespace());
    if t.len() != 64 {
        return Err(format!(
            "la clave pública debe tener exactamente 64 dígitos hex (tiene {} caracteres)",
            t.chars().count()
        ));
    }
    if !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("la clave pública contiene caracteres no hexadecimales".into());
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&t[i * 2..i * 2 + 2], 16)
            .map_err(|_| "la clave pública no es hex válido".to_string())?;
    }
    if out.iter().all(|&b| b == 0) {
        return Err("la clave pública es todo ceros".into());
    }
    Ok(out)
}

/// `true` if the env value is itself a key (64 hex digits) rather than a path.
pub fn looks_inline(value: &str) -> bool {
    let t = value.trim();
    t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Rust source defining `UPDATE_PUBLIC_KEY` (all zeros = updates disabled).
pub fn render(key: &[u8; 32]) -> String {
    let bytes: Vec<String> = key.iter().map(|b| format!("0x{b:02x}")).collect();
    format!(
        "pub const UPDATE_PUBLIC_KEY: [u8; 32] = [{}];\n",
        bytes.join(", ")
    )
}
