//! Signed update feed.
//!
//! Wire format (`feed.json`, served over HTTPS):
//! ```json
//! { "feed": { "schema": 1, "product": "starlight", "channel": "stable",
//!             "version": "0.2.0", "url": "https://…/starlight-0.2.0.zip",
//!             "sha256": "<64 hex>", "size": 12345678,
//!             "published": "2026-12-02T00:00:00Z", "notes": "…" },
//!   "signature": "<128 hex: ed25519 over SIGNING_CONTEXT || canonical(feed)>" }
//! ```
//! `canonical(feed)` = compact JSON, object keys sorted by UTF-8 bytes
//! recursively, serde_json string escaping, integers only (floats rejected), so
//! any re-serialisation of the same document signs identically. The signature
//! is checked (`verify_strict`) **before** the feed is interpreted.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::UpdateError;
use crate::version::Version;

/// Domain separation: a feed signature can never be confused with another
/// ed25519 use of the same key (e.g. widget packages).
pub const SIGNING_CONTEXT: &[u8] = b"starlight-update-feed-v1\0";
pub const PRODUCT: &str = "starlight";
pub const SCHEMA: u32 = 1;
/// Max feed document size.
pub const MAX_FEED_BYTES: usize = 64 * 1024;
/// Max package size accepted from a feed.
pub const MAX_PACKAGE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub schema: u32,
    pub product: String,
    pub channel: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedFeed {
    pub feed: Value,
    pub signature: String,
}

/// A feed whose signature and fields have been checked and which is newer
/// than the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedUpdate {
    pub version: Version,
    pub url: String,
    pub sha256: [u8; 32],
    pub size: u64,
    pub notes: Option<String>,
}

pub fn canonical_json(v: &Value) -> Result<String, UpdateError> {
    let mut out = String::new();
    write_canonical(v, &mut out)?;
    Ok(out)
}

fn write_canonical(v: &Value, out: &mut String) -> Result<(), UpdateError> {
    match v {
        Value::Null | Value::Bool(_) | Value::String(_) => out.push_str(&v.to_string()),
        Value::Number(n) => {
            if !(n.is_i64() || n.is_u64()) {
                return Err(UpdateError::Feed("números no enteros en el feed".into()));
            }
            out.push_str(&n.to_string());
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(x, out)?;
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                write_canonical(&m[k], out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn message(feed: &Value) -> Result<Vec<u8>, UpdateError> {
    let mut m = SIGNING_CONTEXT.to_vec();
    m.extend_from_slice(canonical_json(feed)?.as_bytes());
    Ok(m)
}

/// Signs `feed` (used by the `sign-feed` example / release pipeline).
pub fn sign(feed: &Feed, key: &SigningKey) -> Result<SignedFeed, UpdateError> {
    let value = serde_json::to_value(feed).map_err(|e| UpdateError::Feed(e.to_string()))?;
    let sig = key.sign(&message(&value)?);
    Ok(SignedFeed {
        feed: value,
        signature: crate::hex::encode(&sig.to_bytes()),
    })
}

/// Parses a signed feed document and checks its signature against `public_key`.
pub fn verify(bytes: &[u8], public_key: &[u8; 32]) -> Result<Feed, UpdateError> {
    if bytes.len() > MAX_FEED_BYTES {
        return Err(UpdateError::Feed("feed demasiado grande".into()));
    }
    if public_key.iter().all(|&b| b == 0) {
        return Err(UpdateError::NoPublicKey);
    }
    let doc: SignedFeed =
        serde_json::from_slice(bytes).map_err(|e| UpdateError::Feed(e.to_string()))?;
    let sig = crate::hex::decode::<64>(&doc.signature).ok_or(UpdateError::BadSignature)?;
    let vk = VerifyingKey::from_bytes(public_key).map_err(|_| UpdateError::NoPublicKey)?;
    vk.verify_strict(&message(&doc.feed)?, &Signature::from_bytes(&sig))
        .map_err(|_| UpdateError::BadSignature)?;
    serde_json::from_value(doc.feed).map_err(|e| UpdateError::Feed(e.to_string()))
}

impl Feed {
    /// Checks a (signature-verified) feed against the installed version and
    /// channel. `Ok(None)` = up to date. Anything older is refused as a
    /// downgrade/replay (`Err(Downgrade)`).
    pub fn check(
        &self,
        current: &Version,
        channel: &str,
    ) -> Result<Option<VerifiedUpdate>, UpdateError> {
        if self.schema != SCHEMA || self.product != PRODUCT {
            return Err(UpdateError::Feed(format!(
                "producto/esquema inesperado: {} v{}",
                self.product, self.schema
            )));
        }
        if self.channel != channel {
            return Err(UpdateError::Feed(format!(
                "canal {} distinto de {channel}",
                self.channel
            )));
        }
        let version = Version::parse(&self.version)
            .ok_or_else(|| UpdateError::Feed(format!("versión inválida: {}", self.version)))?;
        match version.cmp(current) {
            std::cmp::Ordering::Less => {
                return Err(UpdateError::Downgrade {
                    offered: version.to_string(),
                    installed: current.to_string(),
                });
            }
            std::cmp::Ordering::Equal => return Ok(None),
            std::cmp::Ordering::Greater => {}
        }
        if !is_https_url(&self.url) {
            return Err(UpdateError::Feed(
                "la URL del paquete debe ser https://".into(),
            ));
        }
        let sha256 = crate::hex::decode::<32>(&self.sha256)
            .ok_or_else(|| UpdateError::Feed("sha256 inválido".into()))?;
        if self.size == 0 || self.size > MAX_PACKAGE_BYTES {
            return Err(UpdateError::Feed(format!(
                "tamaño fuera de rango: {}",
                self.size
            )));
        }
        Ok(Some(VerifiedUpdate {
            version,
            url: self.url.clone(),
            sha256,
            size: self.size,
            notes: self.notes.clone(),
        }))
    }
}

pub fn is_https_url(u: &str) -> bool {
    let Some(rest) = u.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
        && u.len() <= 2048
        && !host.contains('@')
        && u.bytes().all(|b| b.is_ascii_graphic())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    pub(crate) fn feed(version: &str) -> Feed {
        Feed {
            schema: 1,
            product: "starlight".into(),
            channel: "stable".into(),
            version: version.into(),
            url: "https://updates.example/starlight.zip".into(),
            sha256: "ab".repeat(32),
            size: 10,
            published: None,
            notes: Some("ñ \"quoted\"".into()),
        }
    }

    fn signed_bytes(f: &Feed) -> Vec<u8> {
        serde_json::to_vec_pretty(&sign(f, &key()).unwrap()).unwrap()
    }

    #[test]
    fn valid_signature_roundtrip_regardless_of_formatting() {
        let pk = key().verifying_key().to_bytes();
        let f = feed("0.2.0");
        assert_eq!(verify(&signed_bytes(&f), &pk).unwrap(), f);
        // Key order / whitespace in transit do not matter.
        let s = sign(&f, &key()).unwrap();
        let reordered = format!(
            "{{ \"signature\": \"{}\",\n \"feed\": {} }}",
            s.signature,
            serde_json::to_string_pretty(&s.feed).unwrap()
        );
        assert!(verify(reordered.as_bytes(), &pk).is_ok());
    }

    #[test]
    fn tampered_feed_is_rejected() {
        let pk = key().verifying_key().to_bytes();
        let mut doc = sign(&feed("0.2.0"), &key()).unwrap();
        doc.feed["url"] = Value::String("https://evil.example/x.zip".into());
        let bytes = serde_json::to_vec(&doc).unwrap();
        assert!(matches!(
            verify(&bytes, &pk),
            Err(UpdateError::BadSignature)
        ));
    }

    #[test]
    fn tampered_signature_and_wrong_key_are_rejected() {
        let pk = key().verifying_key().to_bytes();
        let mut doc = sign(&feed("0.2.0"), &key()).unwrap();
        let mut sig = doc.signature.into_bytes();
        sig[10] = if sig[10] == b'0' { b'1' } else { b'0' };
        doc.signature = String::from_utf8(sig).unwrap();
        assert!(matches!(
            verify(&serde_json::to_vec(&doc).unwrap(), &pk),
            Err(UpdateError::BadSignature)
        ));

        let other = SigningKey::from_bytes(&[9u8; 32])
            .verifying_key()
            .to_bytes();
        assert!(matches!(
            verify(&signed_bytes(&feed("0.2.0")), &other),
            Err(UpdateError::BadSignature)
        ));
        assert!(matches!(
            verify(&signed_bytes(&feed("0.2.0")), &[0; 32]),
            Err(UpdateError::NoPublicKey)
        ));
    }

    #[test]
    fn downgrade_equal_and_field_checks() {
        let cur = Version::parse("0.2.0").unwrap();
        assert!(matches!(
            feed("0.1.9").check(&cur, "stable"),
            Err(UpdateError::Downgrade { .. })
        ));
        assert_eq!(feed("0.2.0").check(&cur, "stable").unwrap(), None);
        assert!(feed("0.2.0-rc.1").check(&cur, "stable").is_err());
        let up = feed("0.3.0").check(&cur, "stable").unwrap().unwrap();
        assert_eq!(up.version.to_string(), "0.3.0");
        assert!(feed("0.3.0").check(&cur, "beta").is_err());
        let mut f = feed("0.3.0");
        f.url = "http://updates.example/x.zip".into();
        assert!(f.check(&cur, "stable").is_err());
        let mut f = feed("0.3.0");
        f.size = 0;
        assert!(f.check(&cur, "stable").is_err());
        let mut f = feed("0.3.0");
        f.sha256 = "zz".into();
        assert!(f.check(&cur, "stable").is_err());
    }

    #[test]
    fn canonical_rejects_floats_and_sorts_keys() {
        let v: Value = serde_json::from_str(r#"{"b":1,"a":{"d":[1,"x"],"c":null}}"#).unwrap();
        assert_eq!(
            canonical_json(&v).unwrap(),
            r#"{"a":{"c":null,"d":[1,"x"]},"b":1}"#
        );
        assert!(canonical_json(&serde_json::json!({"a": 1.5})).is_err());
    }
}
