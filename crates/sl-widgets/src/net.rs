//! `net.fetch` guard. The broker never opens sockets itself: the host implements [`NetIo`]
//! (DNS + one HTTP exchange) and this module decides what may be sent and what comes back.
//!
//! Rules: `https` only, no userinfo, host must match an *active* `network:<pattern>` (required, or
//! optional and granted), every resolved address must be public ([`is_public_ip`]) and the
//! transport must connect **only** to those pinned addresses (no DNS rebinding), redirects are
//! followed here (never by the transport) and only to the **same host and port** over https, at
//! most [`NetLimits::max_redirects`]; request headers go through an allowlist (no `cookie`,
//! `authorization`, `proxy-*`, `origin`, `referer`, `sec-*`...), responses lose `set-cookie*`;
//! size and time are bounded.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use base64::Engine as _;
use url::{Host, Url};

use crate::manifest::HostPattern;
use crate::rpc::{BodyEncoding, ErrorCode, FetchMethod, FetchParams, FetchResult, RpcError};

/// Monotonic-ish millisecond clock (injectable for tests).
pub trait Clock {
    fn now_ms(&self) -> u64;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetLimits {
    pub max_redirects: u32,
    /// Total budget for the whole fetch (all hops).
    pub timeout_ms: u32,
    pub max_response_bytes: u32,
    pub max_request_body_bytes: u32,
    pub max_url_len: usize,
    pub max_request_headers: usize,
}

impl Default for NetLimits {
    fn default() -> Self {
        Self {
            max_redirects: 3,
            timeout_ms: 15_000,
            max_response_bytes: 2 * 1024 * 1024,
            max_request_body_bytes: 64 * 1024,
            max_url_len: 2048,
            max_request_headers: 32,
        }
    }
}

/// One HTTP exchange the host must perform.
///
/// Transport contract: connect only to `pinned` (TLS with SNI + certificate validation for
/// `host`), send exactly `method`/`url`/`headers`/`body`, **never** follow redirects, never
/// attach cookies, HTTP auth, proxy credentials or client certificates, give up after
/// `timeout_ms`, read at most `max_response_bytes + 1` body bytes (set `truncated`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HopRequest {
    pub method: &'static str,
    pub url: String,
    pub host: String,
    pub port: u16,
    pub pinned: Vec<SocketAddr>,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout_ms: u32,
    pub max_response_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HopResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub truncated: bool,
}

/// Host-provided network I/O.
pub trait NetIo {
    /// Resolves `host` (A + AAAA).
    fn resolve(&mut self, host: &str, port: u16) -> std::io::Result<Vec<IpAddr>>;
    /// Performs one exchange honouring the [`HopRequest`] contract. Errors should use
    /// `networkError` / `timeout`.
    fn send(&mut self, req: &HopRequest) -> Result<HopResponse, RpcError>;
}

/// `true` only for globally routable unicast addresses. Rejects loopback, private (RFC 1918),
/// CGNAT, link-local, unspecified, broadcast, multicast, documentation, benchmarking,
/// reserved, ULA, site-local, discard and IPv4 embedded in IPv6 (mapped, compatible, NAT64,
/// 6to4) when the embedded address is not public; Teredo is rejected outright.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 88 && c == 99)
        || (a == 192 && b == 168)
        || (a == 198 && (18..=19).contains(&b))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224)
}

/// Allow-list: only `2000::/3` global unicast (minus documentation / IETF
/// special-purpose blocks) is public, plus IPv4 carried in `::ffff:0:0/96`
/// (mapped) or `64:ff9b::/96` (NAT64 well-known) when that IPv4 is public.
/// Everything else (SIIT `::ffff:0:0:0/96`, `64:ff9b:1::/48`, `5f00::/16`,
/// ULA, link/site-local, multicast, `::/8`...) is rejected.
fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let embedded = Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
    // NAT64 well-known prefix 64:ff9b::/96 only (64:ff9b:1::/48 is local-use).
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6].iter().all(|&x| x == 0) {
        return is_public_v4(embedded);
    }
    // Global unicast 2000::/3 or nothing.
    if (s[0] & 0xe000) != 0x2000 {
        return false;
    }
    // 6to4 2002::/16 embeds the IPv4 in segments 1-2
    if s[0] == 0x2002 {
        let v4 = Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8);
        return is_public_v4(v4);
    }
    !((s[0] == 0x2001 && s[1] == 0x0db8) // documentation 2001:db8::/32
        || (s[0] == 0x2001 && s[1] < 0x0200) // IETF special-purpose 2001::/23 (Teredo, benchmarking, ORCHID)
        || (s[0] == 0x3fff && s[1] < 0x1000)) // documentation 3fff::/20 (RFC 9637)
}


/// Request headers a widget may set (lowercase). Plus any `x-*` except forwarding headers.
const ALLOWED_HEADERS: &[&str] = &[
    "accept",
    "accept-language",
    "content-type",
    "cache-control",
    "pragma",
    "if-none-match",
    "if-modified-since",
];

fn header_allowed(name: &str) -> bool {
    ALLOWED_HEADERS.contains(&name)
        || (name.starts_with("x-")
            && !name.starts_with("x-forwarded")
            && !matches!(name, "x-real-ip" | "x-client-ip" | "x-http-method-override" | "x-csrf-token" | "x-xsrf-token"))
}

fn is_token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Validated target of one hop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub url: Url,
    pub host: String,
    pub port: u16,
}

/// Parses and checks a URL against the scheme/userinfo/host-pattern rules.
/// `active`: patterns usable now; `pending`: optional patterns not granted (→ `permissionRequired`).
pub fn check_url(raw: &str, active: &[HostPattern], pending: &[HostPattern], limits: &NetLimits) -> Result<Target, RpcError> {
    if raw.len() > limits.max_url_len {
        return Err(RpcError::new(ErrorCode::TooLarge, "URL too long"));
    }
    let mut url = Url::parse(raw).map_err(|e| RpcError::bad_params(format!("invalid URL: {e}")))?;
    if url.scheme() != "https" {
        return Err(RpcError::blocked("only https:// URLs can be fetched"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(RpcError::blocked("credentials in URLs are not allowed"));
    }
    url.set_fragment(None);
    let host = match url.host() {
        Some(Host::Domain(d)) => {
            if d.ends_with('.') || d.is_empty() {
                return Err(RpcError::blocked("invalid host"));
            }
            d.to_owned()
        }
        Some(Host::Ipv4(ip)) => {
            if !is_public_ip(IpAddr::V4(ip)) {
                return Err(RpcError::blocked("private / loopback addresses are not allowed"));
            }
            ip.to_string()
        }
        Some(Host::Ipv6(ip)) => {
            if !is_public_ip(IpAddr::V6(ip)) {
                return Err(RpcError::blocked("private / loopback addresses are not allowed"));
            }
            // Host patterns cannot express IPv6 literals.
            return Err(RpcError::new(ErrorCode::PermissionDenied, "IPv6 literals are not allowed"));
        }
        None => return Err(RpcError::bad_params("URL has no host")),
    };
    let port = url.port_or_known_default().unwrap_or(443);
    if active.iter().any(|p| p.matches(&host, port)) {
        return Ok(Target { url, host, port });
    }
    if let Some(p) = pending.iter().find(|p| p.matches(&host, port)) {
        return Err(RpcError::new(ErrorCode::PermissionRequired, format!("network access to {host} needs a grant"))
            .with_permission(format!("network:{p}")));
    }
    Err(RpcError::new(ErrorCode::PermissionDenied, format!("host `{host}` is not declared in the manifest")))
}

fn sanitize_headers(h: &Option<Vec<(String, String)>>, limits: &NetLimits) -> Result<Vec<(String, String)>, RpcError> {
    let Some(h) = h else { return Ok(Vec::new()) };
    if h.len() > limits.max_request_headers {
        return Err(RpcError::bad_params("too many headers"));
    }
    let mut out = Vec::new();
    for (name, value) in h {
        let lname = name.to_ascii_lowercase();
        if !is_token(&lname) {
            return Err(RpcError::bad_params(format!("invalid header name `{}`", name.escape_debug())));
        }
        if value.len() > 4096 || value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
            return Err(RpcError::bad_params(format!("invalid value for header `{lname}`")));
        }
        // Silently drop forbidden headers (cookie, authorization, origin, ...): the request still
        // goes out, credential-less.
        if header_allowed(&lname) {
            out.push((lname, value.clone()));
        }
    }
    Ok(out)
}

fn is_textual(content_type: &str) -> bool {
    let ct = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    ct.starts_with("text/")
        || ct == "application/json"
        || ct.ends_with("+json")
        || ct == "application/xml"
        || ct.ends_with("+xml")
        || ct == "application/javascript"
}

/// Runs a full fetch: checks, DNS + IP checks, hops with same-host redirects, response filtering.
pub fn fetch(
    params: &FetchParams,
    active: &[HostPattern],
    pending: &[HostPattern],
    limits: &NetLimits,
    io: &mut dyn NetIo,
    clock: &dyn Clock,
) -> Result<FetchResult, RpcError> {
    let start = clock.now_ms();
    let deadline = start + u64::from(limits.timeout_ms);
    let first = check_url(&params.url, active, pending, limits)?;
    let mut method = params.method.unwrap_or(FetchMethod::Get);
    let headers = sanitize_headers(&params.headers, limits)?;
    let mut body = match (&params.body, method) {
        (Some(_), FetchMethod::Get | FetchMethod::Head) => return Err(RpcError::bad_params("GET/HEAD cannot have a body")),
        (Some(b), FetchMethod::Post) => {
            if b.len() > limits.max_request_body_bytes as usize {
                return Err(RpcError::new(ErrorCode::TooLarge, "request body too large"));
            }
            Some(b.as_bytes().to_vec())
        }
        (None, _) => None,
    };
    let mut target = first.clone();
    let mut redirects = 0u32;
    loop {
        let ips = io
            .resolve(&target.host, target.port)
            .map_err(|e| RpcError::new(ErrorCode::NetworkError, format!("DNS lookup failed: {e}")))?;
        if ips.is_empty() {
            return Err(RpcError::new(ErrorCode::NetworkError, "DNS lookup returned no addresses"));
        }
        if let Some(bad) = ips.iter().find(|ip| !is_public_ip(**ip)) {
            return Err(RpcError::blocked(format!("{} resolves to a non-public address ({bad})", target.host)));
        }
        let now = clock.now_ms();
        if now >= deadline {
            return Err(RpcError::new(ErrorCode::Timeout, "fetch timed out"));
        }
        let req = HopRequest {
            method: match method {
                FetchMethod::Get => "GET",
                FetchMethod::Head => "HEAD",
                FetchMethod::Post => "POST",
            },
            url: target.url.to_string(),
            host: target.host.clone(),
            port: target.port,
            pinned: ips.iter().map(|ip| SocketAddr::new(*ip, target.port)).collect(),
            headers: headers.clone(),
            body: body.clone(),
            timeout_ms: (deadline - now).min(u64::from(u32::MAX)) as u32,
            max_response_bytes: limits.max_response_bytes,
        };
        let resp = io.send(&req)?;
        if clock.now_ms() > deadline {
            return Err(RpcError::new(ErrorCode::Timeout, "fetch timed out"));
        }
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("location"))
                .map(|(_, v)| v.as_str())
                .ok_or_else(|| RpcError::new(ErrorCode::NetworkError, "redirect without Location"))?;
            redirects += 1;
            if redirects > limits.max_redirects {
                return Err(RpcError::blocked("too many redirects"));
            }
            let next = target.url.join(loc).map_err(|_| RpcError::blocked("invalid redirect target"))?;
            let next = check_url(next.as_str(), active, &[], limits)
                .map_err(|e| RpcError::blocked(format!("redirect refused: {}", e.message)))?;
            if next.host != first.host || next.port != first.port {
                return Err(RpcError::blocked(format!("redirect to another host ({}) refused", next.host)));
            }
            if resp.status == 303 || (matches!(resp.status, 301 | 302) && method == FetchMethod::Post) {
                method = FetchMethod::Get;
                body = None;
            }
            target = next;
            continue;
        }
        if resp.truncated || resp.body.len() > limits.max_response_bytes as usize {
            return Err(RpcError::new(ErrorCode::TooLarge, "response body too large"));
        }
        let headers: Vec<(String, String)> = resp
            .headers
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .filter(|(k, _)| !k.starts_with("set-cookie") && !k.starts_with("proxy-"))
            .collect();
        let ct = headers.iter().find(|(k, _)| k == "content-type").map(|(_, v)| v.as_str()).unwrap_or("");
        let (body, body_encoding) = match (is_textual(ct), String::from_utf8(resp.body)) {
            (true, Ok(s)) => (s, BodyEncoding::Text),
            (_, Ok(s)) if ct.is_empty() => (s, BodyEncoding::Text),
            (_, Ok(s)) => (base64::engine::general_purpose::STANDARD.encode(s.as_bytes()), BodyEncoding::Base64),
            (_, Err(e)) => (base64::engine::general_purpose::STANDARD.encode(e.as_bytes()), BodyEncoding::Base64),
        };
        return Ok(FetchResult {
            status: resp.status,
            url: target.url.to_string(),
            headers,
            body,
            body_encoding,
            redirected: redirects > 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_classification() {
        for bad in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.1", "169.254.169.254", "100.64.0.1",
            "0.0.0.0", "255.255.255.255", "224.0.0.1", "192.0.2.1", "198.18.0.1", "::1", "::", "fc00::1", "fd12::1",
            "fe80::1", "ff02::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "64:ff9b::a00:1", "2002:c0a8:101::1",
            "2001:db8::1", "2001::1", "fec0::1", "::127.0.0.1",
            // Outside the 2000::/3 allow-list or special-purpose inside it.
            "::ffff:0:127.0.0.1", "::ffff:0:808:808", "3fff::1", "3fff:fff::1", "5f00::1", "64:ff9b:1::a00:1",
            "64:ff9b:1::808:808", "100::1", "4000::1", "e000::1", "2001:2::1", "2002:a00:1::1",
        ] {
            assert!(!is_public_ip(bad.parse().unwrap()), "{bad}");
        }
        for ok in ["1.1.1.1", "8.8.8.8", "172.32.0.1", "100.128.0.1", "2606:4700:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808", "2a00:1450:4001::1", "2002:808:808::1", "2c0f:fb50::1", "3fff:1000::1"] {
            assert!(is_public_ip(ok.parse().unwrap()), "{ok}");
        }
    }

    #[test]
    fn header_filter() {
        let h = Some(vec![
            ("Accept".into(), "application/json".into()),
            ("Cookie".into(), "a=b".into()),
            ("Authorization".into(), "Bearer x".into()),
            ("X-Api-Key".into(), "k".into()),
            ("X-Forwarded-For".into(), "1.2.3.4".into()),
            ("Origin".into(), "https://evil".into()),
            ("Sec-Fetch-Site".into(), "none".into()),
        ]);
        let out = sanitize_headers(&h, &NetLimits::default()).unwrap();
        assert_eq!(out, vec![("accept".into(), "application/json".into()), ("x-api-key".into(), "k".into())]);
        assert!(sanitize_headers(&Some(vec![("x-a".into(), "a\r\nb: c".into())]), &NetLimits::default()).is_err());
        assert!(sanitize_headers(&Some(vec![("bad name".into(), "v".into())]), &NetLimits::default()).is_err());
    }
}
