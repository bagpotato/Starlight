//! Injectable HTTP: the updater only needs "GET this URL, optionally from byte
//! N". Production uses [`ReqwestClient`] (HTTPS via SChannel, redirects only to
//! https); tests use an in-memory fake.

use std::io::Read;

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("red: {0}")]
    Transport(String),
}

pub struct HttpResponse {
    /// 200 = full body from byte 0, 206 = body starts at the requested offset,
    /// anything else is an error for the caller to interpret.
    pub status: u16,
    /// Raw `Content-Range` header (required and checked for a 206).
    pub content_range: Option<String>,
    pub body: Box<dyn Read + Send>,
}

pub trait HttpClient {
    /// `range_from > 0` asks for `Range: bytes=<range_from>-`. A server may
    /// ignore it and answer 200 with the full body.
    fn get(&self, url: &str, range_from: u64) -> Result<HttpResponse, HttpError>;
}

#[cfg(feature = "net")]
pub use real::ReqwestClient;

#[cfg(feature = "net")]
mod real {
    use super::*;
    use std::time::Duration;

    pub struct ReqwestClient {
        client: reqwest::blocking::Client,
    }

    impl ReqwestClient {
        pub fn new() -> Result<Self, HttpError> {
            let client = reqwest::blocking::Client::builder()
                .https_only(true)
                .connect_timeout(Duration::from_secs(20))
                .timeout(Duration::from_secs(30 * 60))
                .user_agent(concat!("Starlight-Updater/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|e| HttpError::Transport(e.to_string()))?;
            Ok(Self { client })
        }
    }

    impl HttpClient for ReqwestClient {
        fn get(&self, url: &str, range_from: u64) -> Result<HttpResponse, HttpError> {
            let mut req = self.client.get(url);
            if range_from > 0 {
                req = req.header("Range", format!("bytes={range_from}-"));
            }
            let resp = req
                .send()
                .map_err(|e| HttpError::Transport(e.to_string()))?;
            let content_range = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            Ok(HttpResponse {
                status: resp.status().as_u16(),
                content_range,
                body: Box::new(resp),
            })
        }
    }
}
