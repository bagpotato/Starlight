//! Custom URI schemes of the UI web context (never registered for web tiles, so
//! remote pages cannot reach them):
//! * `starlight://` — `ui/dist`, tile snapshots and favicons ([`Resources`]).
//! * `starlight-widget://` — installed widget packages ([`sl_widgets::WidgetResources`]).
//!
//! `webkit_web_context_register_uri_scheme` is not in the safe `webkit6` API, so it
//! is wrapped here.

use std::rc::Rc;
use std::sync::{Arc, RwLock};

use webkit6::glib::translate::{FromGlibPtrNone, ToGlibPtr};
use webkit6::{gio, glib, soup};

use super::Shared;

type Handler = Box<dyn Fn(&webkit6::URISchemeRequest)>;

unsafe extern "C" fn trampoline(request: *mut webkit6::ffi::WebKitURISchemeRequest, data: glib::ffi::gpointer) {
    // SAFETY: `data` is the `Box<Handler>` leaked in `register`; `request` is a valid,
    // borrowed `WebKitURISchemeRequest` for the duration of the call.
    unsafe {
        let handler = &*(data as *const Handler);
        let request = webkit6::URISchemeRequest::from_glib_none(request);
        handler(&request);
    }
}

unsafe extern "C" fn destroy(data: glib::ffi::gpointer) {
    // SAFETY: frees the box leaked in `register` exactly once.
    unsafe { drop(Box::from_raw(data as *mut Handler)) };
}

/// `webkit_web_context_register_uri_scheme`, with a Rust closure.
pub fn register(ctx: &webkit6::WebContext, scheme: &str, handler: impl Fn(&webkit6::URISchemeRequest) + 'static) {
    let boxed: Box<Handler> = Box::new(Box::new(handler));
    let scheme = std::ffi::CString::new(scheme).expect("nombre de esquema sin NUL");
    unsafe {
        webkit6::ffi::webkit_web_context_register_uri_scheme(
            ctx.to_glib_none().0,
            scheme.as_ptr(),
            Some(trampoline),
            Box::into_raw(boxed) as glib::ffi::gpointer,
            Some(destroy),
        );
    }
}

/// Answers `request` with a complete in-memory response.
fn respond(request: &webkit6::URISchemeRequest, status: u32, reason: &str, headers: &[(String, String)], body: Vec<u8>) {
    let len = body.len() as i64;
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(body));
    let resp = webkit6::URISchemeResponse::new(&stream, len);
    resp.set_status(status, Some(reason));
    let h = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("content-type") {
            resp.set_content_type(v);
        }
        h.append(k, v);
    }
    resp.set_http_headers(h);
    request.finish_with_response(&resp);
}

/// `Name: value\r\n...` -> pairs (the format the shared resource code produces).
fn parse_headers(raw: &str) -> Vec<(String, String)> {
    raw.split("\r\n")
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .filter(|(k, _)| !k.eq_ignore_ascii_case("content-length"))
        .collect()
}

fn reason_of(status: i32) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        403 => "Forbidden",
        416 => "Range Not Satisfiable",
        _ => "Not Found",
    }
}

/// Registers both schemes on the UI context and marks them secure + CORS-enabled
/// (module scripts of `ui/dist` need CORS; widget iframes are cross-origin).
pub fn install(ctx: &webkit6::WebContext, shared: &Rc<Shared>) {
    if let Some(sec) = ctx.security_manager() {
        for scheme in ["starlight", sl_widgets::WIDGET_SCHEME] {
            sec.register_uri_scheme_as_secure(scheme);
            sec.register_uri_scheme_as_cors_enabled(scheme);
        }
    }

    let s = Rc::downgrade(shared);
    register(ctx, "starlight", move |req| {
        let Some(shared) = s.upgrade() else { return };
        let uri = req.uri().map(|u| u.to_string()).unwrap_or_default();
        let range = req.http_headers().and_then(|h| h.one("Range")).map(|v| v.to_string());
        let served = shared.resources.serve_with_range(&uri, range.as_deref());
        tracing::trace!(%uri, status = served.status, "starlight://");
        let headers = parse_headers(&served.headers());
        let status = served.status.max(0) as u32;
        respond(req, status, reason_of(served.status), &headers, served.body);
    });

    let widgets: Option<Arc<RwLock<sl_widgets::WidgetResources>>> = shared.widgets.clone();
    register(ctx, sl_widgets::WIDGET_SCHEME, move |req| {
        let uri = req.uri().map(|u| u.to_string()).unwrap_or_default();
        let method = req.http_method().map(|m| m.to_string()).unwrap_or_else(|| "GET".into());
        let r = match &widgets {
            Some(res) => res.read().unwrap_or_else(|p| p.into_inner()).resolve(&method, &uri),
            None => sl_widgets::WidgetResources::new().resolve(&method, &uri),
        };
        tracing::debug!(%uri, %method, status = r.status, "recurso de widget");
        let headers: Vec<(String, String)> =
            r.headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("content-length")).cloned().collect();
        respond(req, u32::from(r.status), r.reason, &headers, r.body);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_parsing() {
        let h = parse_headers("Content-Type: text/html\r\nContent-Length: 3\r\nX-A: b: c");
        assert_eq!(h, vec![("Content-Type".into(), "text/html".into()), ("X-A".into(), "b: c".into())]);
    }
}
