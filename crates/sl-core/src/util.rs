use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// New random id (UUID v4, hyphenated).
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Lowercase host of a URL, parsed with the WHATWG URL parser (so `\` ends the authority
/// like `/` does for special schemes, userinfo is dropped and IDNs are punycoded).
/// `https://user@Example.com:8080/a?b` -> `example.com`. Returns `""` when there is none.
pub fn host_of(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default()
}

/// Escapes `%`, `_` and `\` for a `LIKE ... ESCAPE '\'` pattern.
pub fn like_pattern(text: &str) -> String {
    let mut s = String::with_capacity(text.len() + 2);
    s.push('%');
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('%');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_parsing() {
        assert_eq!(host_of("https://Example.com/a"), "example.com");
        assert_eq!(host_of("http://u:p@x.org:8080?q"), "x.org");
        assert_eq!(host_of("http://[::1]:80/"), "[::1]");
        assert_eq!(host_of("about:blank"), "");
        assert_eq!(host_of(r"https://evil.com\@good.com/"), "evil.com");
        assert_eq!(host_of(r"https://good.com\x"), "good.com");
        assert_eq!(host_of("not a url"), "");
    }

    #[test]
    fn like_escaping() {
        assert_eq!(like_pattern("50%_a"), r"%50\%\_a%");
    }
}
