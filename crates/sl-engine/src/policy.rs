//! Pure security policy of the engine (no WebView2): which URLs tiles may load,
//! how origins and the security indicator are derived, how profile ids map to
//! WebView2 profile names, and the popup rate limit. Everything here is unit
//! tested with attack tables.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use sl_ipc::SecurityState;
use url::{Host, Url};

/// URL a tile may be created with / navigated to by the UI: `http(s)://` with a
/// host, or exactly `about:blank`. Everything else (`file:`, `edge:`,
/// `javascript:`, `data:`, `blob:`, custom protocols) is rejected.
pub fn valid_url(url: &str) -> bool {
    if url.eq_ignore_ascii_case("about:blank") {
        return true;
    }
    is_web_url(url)
}

/// `http`/`https` with a non-empty host (no control characters).
fn is_web_url(url: &str) -> bool {
    if url.chars().any(|c| c.is_control()) || url.len() > 32 * 1024 {
        return false;
    }
    match Url::parse(url) {
        Ok(u) => matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty()),
        Err(_) => false,
    }
}

/// A top-level navigation started by the page itself (link, redirect, script).
pub fn top_level_allowed(url: &str) -> bool {
    valid_url(url)
}

/// A subframe navigation inside a tile: web pages plus the local schemes that
/// iframes legitimately use. `file:`, `edge:`, `chrome:` and the like are blocked.
pub fn subframe_allowed(url: &str) -> bool {
    if is_web_url(url) {
        return true;
    }
    let lower = url.trim_start().to_ascii_lowercase();
    ["about:", "data:", "blob:http://", "blob:https://"].iter().any(|p| lower.starts_with(p))
}

/// Security indicator of a top-level URL. `has_cert_error` is the per-navigation
/// flag set by `ServerCertificateErrorDetected` (it wins over the scheme).
///
/// Secure: `https` and potentially-trustworthy `http` hosts (exactly `localhost`,
/// `*.localhost`, `127.0.0.0/8`, `[::1]`) and `about:blank`/`about:srcdoc`.
/// Everything else, including `data:` and `blob:` URLs, is insecure.
pub fn security_of(url: &str, has_cert_error: bool) -> SecurityState {
    if has_cert_error {
        return SecurityState::Error;
    }
    let Ok(u) = Url::parse(url) else { return SecurityState::Insecure };
    match u.scheme() {
        "https" => SecurityState::Secure,
        "http" if is_loopback(&u) => SecurityState::Secure,
        "about" if matches!(u.path(), "blank" | "srcdoc") => SecurityState::Secure,
        _ => SecurityState::Insecure,
    }
}

fn is_loopback(u: &Url) -> bool {
    match u.host() {
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.');
            d == "localhost" || d.ends_with(".localhost")
        }
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Origin of a URL for permission prompts and message-source checks:
/// `scheme://host[:port]`, lowercase, without userinfo, path, query or fragment,
/// default ports stripped. Non-special schemes with an authority (the app's
/// `starlight://app`) keep `scheme://host[:port]`. URLs without a host (`about:`,
/// `data:`, unparsable) give `"null"`.
pub fn origin_of(url: &str) -> String {
    let Ok(u) = Url::parse(url) else { return "null".to_owned() };
    let origin = u.origin();
    if origin.is_tuple() {
        return origin.ascii_serialization();
    }
    match (u.scheme(), u.host_str()) {
        ("blob", _) => "null".to_owned(), // opaque unless the inner URL is special (handled above)
        (scheme, Some(host)) if !host.is_empty() => match u.port() {
            Some(p) => format!("{scheme}://{}:{p}", host.to_ascii_lowercase()),
            None => format!("{scheme}://{}", host.to_ascii_lowercase()),
        },
        _ => "null".to_owned(),
    }
}

/// WebView2 profile name used for the UI webviews (never shared with tiles).
pub const UI_PROFILE_NAME: &str = "starlight-ui";

/// Maximum length of a WebView2 profile name.
const MAX_PROFILE_NAME: usize = 64;

/// WebView2 profile name for a sl-core profile id, or `None` for the default
/// profile (`None` / `"default"` → WebView2's own `Default` profile).
///
/// The mapping is injective even though WebView2 compares profile names
/// ASCII-case-insensitively: lowercase letters, digits and `-` stay, an uppercase
/// letter becomes `~` + its lowercase form, `_` stays (`~`/`_` never collide), and
/// the result is prefixed with `p-` so it never equals `Default` or
/// [`UI_PROFILE_NAME`]. Ids with other characters, or too long to encode, are
/// rejected (`Err`) instead of being silently merged with another profile.
pub fn profile_name(profile_id: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(id) = profile_id else { return Ok(None) };
    if id == sl_default_profile() {
        return Ok(None);
    }
    if id.is_empty() {
        return Err("profileId vacío");
    }
    let mut out = String::from("p-");
    for c in id.chars() {
        match c {
            'a'..='z' | '0'..='9' | '-' | '_' => out.push(c),
            'A'..='Z' => {
                out.push('~');
                out.push(c.to_ascii_lowercase());
            }
            _ => return Err("profileId con caracteres no permitidos (solo [A-Za-z0-9_-])"),
        }
    }
    if out.len() > MAX_PROFILE_NAME {
        return Err("profileId demasiado largo");
    }
    Ok(Some(out))
}

fn sl_default_profile() -> &'static str {
    "default"
}

/// Popups (`window.open`, `target=_blank`) per tile: only user-initiated ones,
/// at most [`PopupLimiter::MAX`] within [`PopupLimiter::WINDOW`].
#[derive(Debug, Default)]
pub struct PopupLimiter {
    recent: VecDeque<Instant>,
}

impl PopupLimiter {
    pub const MAX: usize = 3;
    pub const WINDOW: Duration = Duration::from_secs(10);

    /// Whether a popup requested now may open (and records it if so).
    pub fn allow(&mut self, user_initiated: bool, now: Instant) -> bool {
        if !user_initiated {
            return false;
        }
        while self.recent.front().is_some_and(|t| now.duration_since(*t) >= Self::WINDOW) {
            self.recent.pop_front();
        }
        if self.recent.len() >= Self::MAX {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_allowlist() {
        for ok in [
            "https://example.com",
            "http://example.com/a?b#c",
            "HTTPS://EXAMPLE.COM/",
            "https://127.0.0.1:8080/",
            "http://[::1]/",
            "about:blank",
            "ABOUT:BLANK",
        ] {
            assert!(valid_url(ok), "{ok}");
        }
        for bad in [
            "file:///C:/Windows/win.ini",
            "FILE:///c:/",
            "edge://settings",
            "chrome://version",
            "javascript:alert(1)",
            " javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "blob:https://example.com/uuid",
            "about:srcdoc",
            "about:settings",
            "ms-settings:privacy",
            "mailto:a@b.c",
            "view-source:https://a",
            "starlight://app/base.html",
            "https://",
            "https://exa\nmple.com",
            "\\\\server\\share",
            "C:\\Windows",
            "",
        ] {
            assert!(!valid_url(bad), "{bad:?}");
        }
        assert!(top_level_allowed("https://a.b"));
        assert!(!top_level_allowed("file:///etc/passwd"));
    }

    #[test]
    fn subframes() {
        for ok in ["https://ads.example/", "about:blank", "about:srcdoc", "data:text/html,x", "blob:https://a/b"] {
            assert!(subframe_allowed(ok), "{ok}");
        }
        for bad in ["file:///C:/", "edge://settings", "chrome://gpu", "blob:file:///x", "ms-settings:", "javascript:1"] {
            assert!(!subframe_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn security_table() {
        use SecurityState::*;
        let table: &[(&str, bool, SecurityState)] = &[
            ("https://example.com", false, Secure),
            ("https://example.com", true, Error),
            ("http://example.com", false, Insecure),
            ("http://localhost:3000/", false, Secure),
            ("http://LOCALHOST/", false, Secure),
            ("http://app.localhost/", false, Secure),
            ("http://127.0.0.1/", false, Secure),
            ("http://127.8.9.1/", false, Secure),
            ("http://[::1]:8080/", false, Secure),
            // prefix tricks of the old implementation
            ("http://localhost.attacker.com/", false, Insecure),
            ("http://127.0.0.1.attacker.com/", false, Insecure),
            ("http://localhost@evil.com/", false, Insecure),
            ("http://127.0.0.1@evil.com/", false, Insecure),
            ("data:text/html,hi", false, Insecure),
            ("blob:http://localhost/x", false, Insecure),
            ("blob:https://example.com/x", false, Insecure),
            ("file:///C:/", false, Insecure),
            ("edge://settings", false, Insecure),
            ("about:blank", false, Secure),
            ("about:blank", true, Error),
            ("garbage", false, Insecure),
        ];
        for (url, cert, want) in table {
            assert_eq!(security_of(url, *cert), *want, "{url} cert={cert}");
        }
    }

    #[test]
    fn origin_table() {
        let table: &[(&str, &str)] = &[
            ("https://a.b:8080/x?y#z", "https://a.b:8080"),
            ("https://A.B/x", "https://a.b"),
            ("HTTPS://Example.COM:443/path", "https://example.com"),
            ("http://example.com:80/", "http://example.com"),
            ("http://example.com:8080/", "http://example.com:8080"),
            ("https://accounts.google.com@evil.com/", "https://evil.com"),
            ("https://user:pass@site.example/", "https://site.example"),
            ("https://evil.com\\@good.com/", "https://evil.com"),
            ("https://[::1]:443/", "https://[::1]"),
            ("starlight://app/base.html", "starlight://app"),
            ("STARLIGHT://APP/overlay.html", "starlight://app"),
            ("starlight://app:99/x", "starlight://app:99"),
            ("http://localhost:5173/base.html", "http://localhost:5173"),
            ("blob:https://example.com/uuid", "https://example.com"),
            ("about:blank", "null"),
            ("data:text/html,hi", "null"),
            ("file:///C:/x", "null"),
            ("not a url", "null"),
            ("", "null"),
        ];
        for (url, want) in table {
            assert_eq!(origin_of(url), *want, "{url}");
        }
    }

    #[test]
    fn profile_names_are_injective() {
        assert_eq!(profile_name(None), Ok(None));
        assert_eq!(profile_name(Some("default")), Ok(None));
        let a = profile_name(Some("Work")).unwrap().unwrap();
        let b = profile_name(Some("work")).unwrap().unwrap();
        assert_ne!(a.to_ascii_lowercase(), b.to_ascii_lowercase(), "case-insensitive collision");
        assert_eq!(b, "p-work");
        // The old sanitizer mapped all of these to the same name.
        let names: Vec<String> = ["a_b", "a-b", "ab", "aB", "Ab", "a~b"]
            .iter()
            .filter_map(|p| profile_name(Some(p)).ok().flatten())
            .collect();
        assert_eq!(names.len(), 5, "a~b is rejected");
        let lower: std::collections::HashSet<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        assert_eq!(lower.len(), names.len());
        let uuid = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
        assert_eq!(profile_name(Some(uuid)).unwrap().unwrap(), format!("p-{uuid}"));
        for bad in ["", "a/b", "a b", "ñ", "../x", "x:y"] {
            assert!(profile_name(Some(bad)).is_err(), "{bad:?}");
        }
        assert!(profile_name(Some(&"A".repeat(40))).is_err(), "too long once encoded");
        assert!(!profile_name(Some("Default")).unwrap().unwrap().eq_ignore_ascii_case("default"));
        assert!(!profile_name(Some("starlight-ui")).unwrap().unwrap().eq_ignore_ascii_case(UI_PROFILE_NAME));
    }

    #[test]
    fn popups_need_a_gesture_and_are_rate_limited() {
        let mut l = PopupLimiter::default();
        let t0 = Instant::now();
        assert!(!l.allow(false, t0));
        assert!(l.allow(true, t0));
        assert!(l.allow(true, t0));
        assert!(l.allow(true, t0));
        assert!(!l.allow(true, t0 + Duration::from_secs(1)), "4th within the window");
        assert!(l.allow(true, t0 + PopupLimiter::WINDOW), "window slid");
    }
}
