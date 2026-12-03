//! Mapping from WebView2 resource contexts to adblock request types.
//!
//! Pure, allocation-free functions so the engine crate can call them from the
//! `WebResourceRequested` handler without pulling in any WebView2 types here.

use serde::{Deserialize, Serialize};

/// Mirror of `COREWEBVIEW2_WEB_RESOURCE_CONTEXT` (values are the raw `i32`s WebView2 reports).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum WebResourceContext {
    All = 0,
    Document = 1,
    Stylesheet = 2,
    Image = 3,
    Media = 4,
    Font = 5,
    Script = 6,
    XmlHttpRequest = 7,
    Fetch = 8,
    TextTrack = 9,
    EventSource = 10,
    Websocket = 11,
    Manifest = 12,
    SignedExchange = 13,
    Ping = 14,
    CspViolationReport = 15,
    Other = 16,
}

impl WebResourceContext {
    /// Converts the raw value of `ICoreWebView2WebResourceRequestedEventArgs::ResourceContext`.
    /// Unknown (future) values map to [`WebResourceContext::Other`].
    pub const fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::All,
            1 => Self::Document,
            2 => Self::Stylesheet,
            3 => Self::Image,
            4 => Self::Media,
            5 => Self::Font,
            6 => Self::Script,
            7 => Self::XmlHttpRequest,
            8 => Self::Fetch,
            9 => Self::TextTrack,
            10 => Self::EventSource,
            11 => Self::Websocket,
            12 => Self::Manifest,
            13 => Self::SignedExchange,
            14 => Self::Ping,
            15 => Self::CspViolationReport,
            _ => Self::Other,
        }
    }
}

/// Request type understood by the blocker (subset of ABP `$type` options).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RequestType {
    /// Top-level navigation.
    Document,
    /// Navigation inside an iframe.
    Subdocument,
    Script,
    Image,
    Stylesheet,
    Xhr,
    Fetch,
    Media,
    Font,
    Websocket,
    Ping,
    CspReport,
    Other,
}

impl RequestType {
    /// String accepted by `adblock::request::Request::new` (`cpt` type names).
    ///
    /// `fetch` is reported as `xmlhttprequest`, as uBlock Origin and EasyList do: the
    /// `$xmlhttprequest` option is meant to cover both.
    pub const fn as_adblock_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Subdocument => "subdocument",
            Self::Script => "script",
            Self::Image => "image",
            Self::Stylesheet => "stylesheet",
            Self::Xhr | Self::Fetch => "xmlhttprequest",
            Self::Media => "media",
            Self::Font => "font",
            Self::Websocket => "websocket",
            Self::Ping => "ping",
            Self::CspReport => "csp_report",
            Self::Other => "other",
        }
    }

    /// Whether this is a frame navigation (top-level or iframe).
    pub const fn is_document(self) -> bool {
        matches!(self, Self::Document | Self::Subdocument)
    }
}

/// Maps a WebView2 resource context to a request type.
///
/// WebView2 reports both top-level and iframe navigations as `DOCUMENT`; the host
/// knows which one it is (e.g. the request URL equals the pending navigation URL of
/// the tile), so it passes `is_main_frame`.
pub const fn request_type_for(ctx: WebResourceContext, is_main_frame: bool) -> RequestType {
    match ctx {
        WebResourceContext::Document if is_main_frame => RequestType::Document,
        WebResourceContext::Document => RequestType::Subdocument,
        WebResourceContext::Stylesheet => RequestType::Stylesheet,
        WebResourceContext::Image => RequestType::Image,
        WebResourceContext::Media | WebResourceContext::TextTrack => RequestType::Media,
        WebResourceContext::Font => RequestType::Font,
        WebResourceContext::Script => RequestType::Script,
        WebResourceContext::XmlHttpRequest => RequestType::Xhr,
        WebResourceContext::Fetch => RequestType::Fetch,
        WebResourceContext::Websocket => RequestType::Websocket,
        WebResourceContext::Ping => RequestType::Ping,
        WebResourceContext::CspViolationReport => RequestType::CspReport,
        WebResourceContext::All
        | WebResourceContext::EventSource
        | WebResourceContext::Manifest
        | WebResourceContext::SignedExchange
        | WebResourceContext::Other => RequestType::Other,
    }
}

/// Convenience: raw `i32` context straight from WebView2.
pub const fn request_type_from_raw(raw_ctx: i32, is_main_frame: bool) -> RequestType {
    request_type_for(WebResourceContext::from_raw(raw_ctx), is_main_frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_every_context() {
        let cases = [
            (1, true, RequestType::Document),
            (1, false, RequestType::Subdocument),
            (2, false, RequestType::Stylesheet),
            (3, false, RequestType::Image),
            (4, false, RequestType::Media),
            (5, false, RequestType::Font),
            (6, false, RequestType::Script),
            (7, false, RequestType::Xhr),
            (8, false, RequestType::Fetch),
            (9, false, RequestType::Media),
            (10, false, RequestType::Other),
            (11, false, RequestType::Websocket),
            (12, false, RequestType::Other),
            (13, false, RequestType::Other),
            (14, false, RequestType::Ping),
            (15, false, RequestType::CspReport),
            (16, false, RequestType::Other),
            (0, false, RequestType::Other),
            (999, false, RequestType::Other),
            (-1, true, RequestType::Other),
        ];
        for (raw, main, expected) in cases {
            assert_eq!(request_type_from_raw(raw, main), expected, "raw={raw}");
        }
    }

    #[test]
    fn adblock_strings() {
        assert_eq!(RequestType::Xhr.as_adblock_str(), "xmlhttprequest");
        assert_eq!(RequestType::Fetch.as_adblock_str(), "xmlhttprequest");
        assert_eq!(RequestType::Subdocument.as_adblock_str(), "subdocument");
        assert_eq!(RequestType::Websocket.as_adblock_str(), "websocket");
        assert!(RequestType::Document.is_document());
        assert!(!RequestType::Image.is_document());
    }
}
