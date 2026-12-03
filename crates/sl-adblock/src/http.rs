//! Production [`HttpFetcher`] over `reqwest` (feature `http`; TLS via SChannel on Windows).

use crate::updater::{FetchError, FetchRequest, FetchResponse, HttpFetcher};
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};

/// HTTPS-only fetcher that streams the body and aborts past `max_bytes`.
#[derive(Debug, Clone)]
pub struct ReqwestFetcher {
    client: reqwest::Client,
}

impl ReqwestFetcher {
    pub fn new() -> Result<Self, FetchError> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .user_agent(concat!("Starlight-adblock/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| FetchError::Network(e.to_string()))?;
        Ok(Self { client })
    }
}

impl HttpFetcher for ReqwestFetcher {
    async fn fetch(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        let mut rb = self.client.get(&req.url).timeout(req.timeout);
        if let Some(etag) = &req.if_none_match {
            rb = rb.header(IF_NONE_MATCH, etag);
        }
        if let Some(lm) = &req.if_modified_since {
            rb = rb.header(IF_MODIFIED_SINCE, lm);
        }
        let net = |e: reqwest::Error| {
            if e.is_timeout() {
                FetchError::Timeout
            } else {
                FetchError::Network(e.to_string())
            }
        };
        let mut resp = rb.send().await.map_err(net)?;
        let status = resp.status().as_u16();
        if status == 304 {
            return Ok(FetchResponse::NotModified);
        }
        if status != 200 {
            return Err(FetchError::Status(status));
        }
        if resp
            .content_length()
            .is_some_and(|n| n > req.max_bytes as u64)
        {
            return Err(FetchError::TooLarge(req.max_bytes));
        }
        let header = |name| {
            resp.headers()
                .get(name)
                .and_then(|v: &reqwest::header::HeaderValue| v.to_str().ok())
                .map(str::to_string)
        };
        let etag = header(ETAG);
        let last_modified = header(LAST_MODIFIED);
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(net)? {
            if body.len() + chunk.len() > req.max_bytes {
                return Err(FetchError::TooLarge(req.max_bytes));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(FetchResponse::Ok {
            body,
            etag,
            last_modified,
        })
    }
}
