//! Host normalization and the per-site allowlist.

use std::collections::BTreeSet;

/// Normalizes a host or URL to the key used by the allowlist.
///
/// Accepts `"https://www.Example.com/path"`, `"example.com"`, `"EXAMPLE.com."` or an
/// IDN (`"bücher.de"` → `"xn--bcher-kva.de"`). Lowercases, drops a trailing dot and a
/// leading `www.` (unless what remains is a public suffix: `www.com` stays `www.com`).
/// Returns `None` for inputs without a host (e.g. `about:blank`), URLs whose scheme is
/// not http(s)/ws(s) (`file://host/x`) and inputs with user info (`mailto:a@host`).
pub fn normalize_host(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if !input.contains("://") && (input.ends_with(':') || input.contains('@')) {
        return None;
    }
    let parsed = if input.contains("://") {
        url::Url::parse(input).ok()?
    } else {
        url::Url::parse(&format!("http://{input}")).ok()?
    };
    if !matches!(parsed.scheme(), "http" | "https" | "ws" | "wss")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let is_ip = !matches!(parsed.host()?, url::Host::Domain(_));
    let host = parsed
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    if !is_ip
        && let Some(rest) = host.strip_prefix("www.")
        && rest.contains('.')
        && !is_public_suffix(rest)
    {
        return Some(rest.to_string());
    }
    Some(host)
}

/// Whether `host` (lowercase, no trailing dot) is a public suffix such as `com` or
/// `co.uk`, using adblock-rust's embedded public suffix list: `host` is a suffix when
/// `x.<host>` is itself a registrable domain. Bare single-label hosts other than
/// `localhost` and IP addresses are always treated as public suffixes.
pub(crate) fn is_public_suffix(host: &str) -> bool {
    if host == "localhost" || host.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    if !host.contains('.') {
        return true;
    }
    match adblock::url_parser::parse_url(&format!("https://x.{host}/")) {
        Some(u) => u.domain() == u.hostname(),
        None => true,
    }
}

/// Set of sites where blocking is disabled. An entry also covers its subdomains
/// (`example.com` allows `news.example.com`).
#[derive(Debug, Default, Clone)]
pub struct Allowlist {
    hosts: BTreeSet<String>,
}

impl Allowlist {
    /// Adds a site; returns the normalized key, or `None` if the input has no host or is
    /// a public suffix (`com`, `co.uk`), which would allowlist every site under it.
    pub fn insert(&mut self, host_or_url: &str) -> Option<String> {
        let host = normalize_host(host_or_url)?;
        if is_public_suffix(&host) {
            return None;
        }
        self.hosts.insert(host.clone());
        Some(host)
    }

    /// Removes a site; returns whether it was present.
    pub fn remove(&mut self, host_or_url: &str) -> bool {
        normalize_host(host_or_url).is_some_and(|h| self.hosts.remove(&h))
    }

    pub fn clear(&mut self) {
        self.hosts.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }

    /// Sorted list of normalized hosts (for persistence in settings).
    pub fn hosts(&self) -> Vec<String> {
        self.hosts.iter().cloned().collect()
    }

    /// Whether `host_or_url` (or one of its parent domains) is allowlisted.
    pub fn contains(&self, host_or_url: &str) -> bool {
        if self.hosts.is_empty() {
            return false;
        }
        match normalize_host(host_or_url) {
            Some(host) => self.contains_normalized(&host),
            None => false,
        }
    }

    pub(crate) fn contains_normalized(&self, host: &str) -> bool {
        let mut rest = host;
        loop {
            if !rest.contains('.') && rest != host && rest != "localhost" {
                return false;
            }
            if self.hosts.contains(rest) {
                return true;
            }
            match rest.find('.') {
                Some(i) => rest = &rest[i + 1..],
                None => return false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(
            normalize_host("https://www.Example.com/a?b").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            normalize_host("EXAMPLE.com.").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            normalize_host("example.com:8080").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            normalize_host("bücher.de").as_deref(),
            Some("xn--bcher-kva.de")
        );
        assert_eq!(normalize_host("  "), None);
        assert_eq!(normalize_host("about:blank"), None);
    }

    #[test]
    fn subdomains_are_covered() {
        let mut a = Allowlist::default();
        assert_eq!(
            a.insert("https://www.example.com/").as_deref(),
            Some("example.com")
        );
        assert!(a.contains("example.com"));
        assert!(a.contains("https://news.example.com/x"));
        assert!(!a.contains("notexample.com"));
        assert!(!a.contains("example.org"));
        assert!(a.remove("WWW.EXAMPLE.COM"));
        assert!(!a.contains("example.com"));
    }

    #[test]
    fn public_suffixes_and_foreign_schemes_are_rejected() {
        assert_eq!(normalize_host("www.com").as_deref(), Some("www.com"));
        assert_eq!(normalize_host("www.localhost").as_deref(), Some("www.localhost"));
        assert_eq!(normalize_host("www.newgtld").as_deref(), Some("www.newgtld"));
        assert_eq!(normalize_host("https://www.co.uk/").as_deref(), Some("www.co.uk"));
        assert_eq!(normalize_host("mailto:user@example.com"), None);
        assert_eq!(normalize_host("user@example.com"), None);
        assert_eq!(normalize_host("example.com:"), None);
        assert_eq!(normalize_host("https://user@example.com/"), None);
        assert_eq!(normalize_host("file://evil.com/x"), None);
        assert_eq!(normalize_host("ftp://example.com/"), None);
        assert_eq!(normalize_host("http://127.0.0.1:8080/").as_deref(), Some("127.0.0.1"));

        let mut a = Allowlist::default();
        assert_eq!(a.insert("com"), None);
        assert_eq!(a.insert("co.uk"), None);
        assert_eq!(a.insert("newgtld"), None);
        assert_eq!(a.insert("www.com").as_deref(), Some("www.com"));
        assert!(!a.contains("https://news.example.com/"));
        assert_eq!(a.insert("localhost").as_deref(), Some("localhost"));
        assert_eq!(a.insert("example.co.uk").as_deref(), Some("example.co.uk"));
        assert!(a.contains("https://shop.example.co.uk/"));
        assert!(!a.contains("https://other.co.uk/"));
    }
}
