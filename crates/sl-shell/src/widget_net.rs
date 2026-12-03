//! `NetIo` for the widget broker (`sl.net.fetch`): a real HTTPS client with the
//! `sl_widgets::HopRequest` contract enforced here as well (defence in depth):
//!
//! * DNS through the system resolver; the broker rejects non-public answers, and
//!   [`check_hop`] re-checks every pinned address (loopback, private, link-local, CGNAT,
//!   ULA, metadata... are refused) before anything is sent.
//! * The TCP connection goes **only** to the pinned addresses (`resolve_to_addrs`), never
//!   through a proxy, TLS validated for the original host.
//! * No redirects (the broker follows them itself, same host only), no cookie store, no
//!   HTTP auth, no referer; time budget per hop; the body is read with a hard cap.

use std::net::{IpAddr, ToSocketAddrs};
use std::time::Duration;

use sl_widgets::rpc::{ErrorCode, RpcError};
use sl_widgets::{HopRequest, HopResponse, NetIo, is_public_ip};

/// Why a hop is refused before any connection is made.
pub fn check_hop(req: &HopRequest) -> Result<(), RpcError> {
    let blocked = |m: &str| RpcError::new(ErrorCode::NetworkBlocked, m.to_owned());
    if req.pinned.is_empty() {
        return Err(blocked("no pinned address"));
    }
    if let Some(bad) = req.pinned.iter().find(|a| !is_public_ip(a.ip())) {
        return Err(blocked(&format!("non-public address {}", bad.ip())));
    }
    if req.pinned.iter().any(|a| a.port() != req.port) {
        return Err(blocked("pinned port differs from the request port"));
    }
    let url = url::Url::parse(&req.url).map_err(|_| blocked("invalid URL"))?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(blocked("only credential-less https:// URLs"));
    }
    let host_ok = match url.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case(&req.host),
        Some(url::Host::Ipv4(ip)) => ip.to_string() == req.host,
        _ => false,
    };
    if !host_ok || url.port_or_known_default() != Some(req.port) {
        return Err(blocked("URL does not match the pinned host"));
    }
    if req.headers.iter().any(|(k, _)| {
        let k = k.to_ascii_lowercase();
        matches!(k.as_str(), "cookie" | "authorization" | "proxy-authorization" | "host" | "origin" | "referer")
    }) {
        return Err(blocked("forbidden request header"));
    }
    Ok(())
}

/// Production transport (reqwest over SChannel), driven from the widget thread.
pub struct HttpsNet {
    rt: tokio::runtime::Handle,
}

impl HttpsNet {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self { rt }
    }
}

fn net_err(e: &reqwest::Error) -> RpcError {
    if e.is_timeout() {
        RpcError::new(ErrorCode::Timeout, "request timed out")
    } else {
        tracing::debug!("widget fetch: {e}");
        RpcError::new(ErrorCode::NetworkError, "network error")
    }
}

async fn send(req: HopRequest) -> Result<HopResponse, RpcError> {
    let timeout = Duration::from_millis(u64::from(req.timeout_ms.max(1)));
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .resolve_to_addrs(&req.host, &req.pinned)
        .connect_timeout(timeout.min(Duration::from_secs(10)))
        .timeout(timeout)
        .user_agent(concat!("Starlight-widget/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| net_err(&e))?;
    let method = reqwest::Method::from_bytes(req.method.as_bytes())
        .map_err(|_| RpcError::new(ErrorCode::BadParams, "invalid method"))?;
    let mut rb = client.request(method, &req.url);
    for (k, v) in &req.headers {
        rb = rb.header(k.as_str(), v.as_str());
    }
    if let Some(b) = &req.body {
        rb = rb.body(b.clone());
    }
    let mut resp = rb.send().await.map_err(|e| net_err(&e))?;
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.as_str().to_owned(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect();
    let max = req.max_response_bytes as usize;
    let mut body = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = resp.chunk().await.map_err(|e| net_err(&e))? {
        if body.len() + chunk.len() > max {
            truncated = true;
            break;
        }
        body.extend_from_slice(&chunk);
    }
    Ok(HopResponse { status, headers, body, truncated })
}

impl NetIo for HttpsNet {
    fn resolve(&mut self, host: &str, port: u16) -> std::io::Result<Vec<IpAddr>> {
        let mut ips: Vec<IpAddr> = (host, port).to_socket_addrs()?.map(|a| a.ip()).collect();
        ips.sort();
        ips.dedup();
        Ok(ips)
    }

    fn send(&mut self, req: &HopRequest) -> Result<HopResponse, RpcError> {
        check_hop(req)?;
        self.rt.block_on(send(req.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    fn hop(url: &str, host: &str, pinned: &[&str]) -> HopRequest {
        HopRequest {
            method: "GET",
            url: url.into(),
            host: host.into(),
            port: 443,
            pinned: pinned.iter().map(|p| p.parse::<SocketAddr>().unwrap()).collect(),
            headers: vec![("accept".into(), "application/json".into())],
            body: None,
            timeout_ms: 1000,
            max_response_bytes: 1024,
        }
    }

    #[test]
    fn ip_filter_rejects_private_pins() {
        assert!(check_hop(&hop("https://api.example.com/x", "api.example.com", &["93.184.216.34:443"])).is_ok());
        for bad in [
            "127.0.0.1:443",
            "10.0.0.8:443",
            "192.168.1.10:443",
            "172.16.0.1:443",
            "169.254.169.254:443",
            "100.64.0.1:443",
            "0.0.0.0:443",
            "[::1]:443",
            "[fe80::1]:443",
            "[fd00::1]:443",
            "[::ffff:127.0.0.1]:443",
        ] {
            let r = check_hop(&hop("https://api.example.com/x", "api.example.com", &["93.184.216.34:443", bad]));
            assert_eq!(r.unwrap_err().code, ErrorCode::NetworkBlocked, "{bad}");
        }
        assert!(check_hop(&hop("https://api.example.com/", "api.example.com", &[])).is_err(), "nothing pinned");
    }

    #[test]
    fn hop_must_match_its_pin() {
        let ok = "93.184.216.34:443";
        assert!(check_hop(&hop("http://api.example.com/", "api.example.com", &[ok])).is_err(), "https only");
        assert!(check_hop(&hop("https://u:p@api.example.com/", "api.example.com", &[ok])).is_err(), "userinfo");
        assert!(check_hop(&hop("https://evil.com/", "api.example.com", &[ok])).is_err(), "other host");
        assert!(check_hop(&hop("https://api.example.com:8443/", "api.example.com", &[ok])).is_err(), "other port");
        assert!(check_hop(&hop("https://api.example.com/", "api.example.com", &["93.184.216.34:80"])).is_err());
        let mut h = hop("https://api.example.com/", "api.example.com", &[ok]);
        h.headers.push(("Cookie".into(), "a=b".into()));
        assert!(check_hop(&h).is_err(), "credentials never leave");
    }

    #[test]
    fn send_refuses_private_targets_without_connecting() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut net = HttpsNet::new(rt.handle().clone());
        let r = net.send(&hop("https://localhost/", "localhost", &["127.0.0.1:443"]));
        assert_eq!(r.unwrap_err().code, ErrorCode::NetworkBlocked);
    }
}
