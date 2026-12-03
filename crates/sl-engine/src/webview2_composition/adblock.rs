//! Ad/tracker blocking of web tiles (PLAN.md §7 "Bloqueador") over `sl_adblock::Blocker`.
//!
//! * Network: `AddWebResourceRequestedFilterWithRequestSourceKinds("*", ALL, ALL)`
//!   (ICoreWebView2_22, so iframes and workers are covered) on **tile** webviews only; every
//!   request goes through [`sl_adblock::Blocker::check_for_tile`] and a blocked one gets an
//!   empty `204` (or the list's redirect resource).
//! * Stats: reset on every top-level navigation, removed when the tile is destroyed; the
//!   engine emits a throttled `tile.blockedCount`.
//! * Cosmetic: a `<style>` with the page's hide selectors, injected with `ExecuteScript` when
//!   the new document starts loading and again at `DOMContentLoaded`. The script is a constant
//!   template; the only variable part is the CSS (from the filter lists, never from the page),
//!   embedded as a JSON string literal.

use std::sync::Arc;

use base64::Engine as _;
use sl_adblock::{Blocker, request_type_from_raw};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, Interface};

use super::Internal;
use super::tile::Live;
use super::tile_events::TileCtx;
use super::util::{get, get_string};

/// `COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT`.
const CONTEXT_DOCUMENT: i32 = 1;
/// Largest redirect resource we decode (they are tiny: noop.js, 1x1 gif...).
const MAX_REDIRECT_BYTES: usize = 64 * 1024;

/// `uri` without its fragment (requests never carry one; navigation URIs may).
fn strip_fragment(uri: &str) -> &str {
    uri.split('#').next().unwrap_or(uri)
}

/// A `Document` request is the tile's main frame when it is the pending top-level
/// navigation; any other document request is an iframe.
pub fn is_main_frame(context: i32, uri: &str, pending_navigation: Option<&str>) -> bool {
    context == CONTEXT_DOCUMENT && pending_navigation.is_some_and(|p| strip_fragment(p) == strip_fragment(uri))
}

/// Decodes the `data:<mime>;base64,<payload>` redirect resources of adblock-rust. The MIME
/// type must be a plain `type/subtype` (it becomes a response header).
pub fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    let mime = mime.split(';').next().unwrap_or("");
    let valid_token = |s: &str| {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'+' | b'.' | b'_'))
    };
    let (ty, sub) = mime.split_once('/')?;
    if !valid_token(ty) || !valid_token(sub) {
        return None;
    }
    if payload.len() > MAX_REDIRECT_BYTES * 4 / 3 + 4 {
        return None;
    }
    let body = base64::engine::general_purpose::STANDARD.decode(payload).ok()?;
    Some((mime.to_ascii_lowercase(), body))
}

/// The cosmetic-filter script: inserts one `<style>` (once per document). `css` is embedded
/// as a JSON string, so no character of it can end the literal or the script.
pub fn cosmetic_script(css: &str) -> String {
    let lit = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        "(()=>{{try{{const d=document;if(d.querySelector('style[data-sl-cosmetic]'))return;\
const s=d.createElement('style');s.setAttribute('data-sl-cosmetic','');s.textContent={lit};\
(d.head||d.documentElement).appendChild(s);}}catch(_){{}}}})();"
    )
}

impl TileCtx {
    /// A top-level navigation to `uri` was allowed: new page, new stats, new cosmetic CSS.
    pub(super) fn adblock_navigation_starting(&self, uri: &str) {
        *self.pending_nav.borrow_mut() = Some(uri.to_owned());
        *self.top_url.borrow_mut() = uri.to_owned();
        let Some(b) = &self.shared.blocker else { return };
        b.stats().reset_tile(&self.id);
        self.push(Internal::Blocked { id: self.id.clone() });
        *self.pending_css.borrow_mut() = b.style_sheet_for(uri);
    }

    /// The top-level navigation finished: later `Document` requests (iframes,
    /// even one with the page's own URL) are no longer the main frame.
    pub(super) fn adblock_navigation_completed(&self) {
        self.pending_nav.borrow_mut().take();
    }

    /// The committed top-level URL changed (also same-document navigations).
    pub(super) fn adblock_source_changed(&self, url: &str) {
        *self.top_url.borrow_mut() = url.to_owned();
    }

    /// Injects the pending cosmetic CSS into the current document of `wv`.
    pub(super) fn adblock_inject(&self, wv: &ICoreWebView2) {
        let Some(css) = self.pending_css.borrow().clone() else { return };
        unsafe {
            if let Err(e) = wv.ExecuteScript(&HSTRING::from(cosmetic_script(&css)), None) {
                tracing::debug!(tile = %self.id, "filtro cosmético: {e}");
            }
        }
    }
}

/// Registers the network filter and handler of one tile (no-op without a blocker or
/// without ICoreWebView2_22: an older runtime only gets cosmetic filtering).
pub(super) unsafe fn register(
    live: &Live,
    ctx: &std::rc::Rc<TileCtx>,
    env: &ICoreWebView2Environment,
) -> windows::core::Result<()> {
    let Some(blocker) = ctx.shared.blocker.clone() else { return Ok(()) };
    let Ok(wv22) = live.wv.cast::<ICoreWebView2_22>() else {
        tracing::warn!("ICoreWebView2_22 no disponible: el bloqueador de red no se activa");
        return Ok(());
    };
    let mut token = 0i64;
    unsafe {
        wv22.AddWebResourceRequestedFilterWithRequestSourceKinds(
            &HSTRING::from("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?;
        let (c, env) = (ctx.clone(), env.clone());
        live.wv.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                on_request(&c, &env, &blocker, &a)
            })),
            &mut token,
        )?;
    }
    Ok(())
}

fn on_request(
    c: &TileCtx,
    env: &ICoreWebView2Environment,
    blocker: &Arc<Blocker>,
    a: &ICoreWebView2WebResourceRequestedEventArgs,
) -> windows::core::Result<()> {
    unsafe {
        let uri = get_string(|p| a.Request()?.Uri(p))?;
        let context = get(|p| a.ResourceContext(p))?.0;
        let main = is_main_frame(context, &uri, c.pending_nav.borrow().as_deref());
        let ty = request_type_from_raw(context, main);
        let source = if main { String::new() } else { c.top_url.borrow().clone() };
        let d = blocker.check_for_tile(&c.id, &uri, &source, ty);
        if !d.block {
            return Ok(());
        }
        let resp = match d.redirect.as_deref().and_then(decode_data_url) {
            Some((mime, body)) => {
                let stream = SHCreateMemStream(Some(&body));
                env.CreateWebResourceResponse(
                    stream.as_ref(),
                    200,
                    &HSTRING::from("OK"),
                    &HSTRING::from(format!("Content-Type: {mime}\r\nX-Content-Type-Options: nosniff")),
                )?
            }
            None => env.CreateWebResourceResponse(None, 204, &HSTRING::from("No Content"), &HSTRING::new())?,
        };
        a.SetResponse(&resp)?;
        tracing::trace!(tile = %c.id, %uri, "petición bloqueada");
        c.push(Internal::Blocked { id: c.id.clone() });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_frame_detection() {
        assert!(is_main_frame(1, "https://a.com/x", Some("https://a.com/x#frag")));
        assert!(!is_main_frame(1, "https://ads.com/frame", Some("https://a.com/x")), "iframe document");
        assert!(!is_main_frame(6, "https://a.com/x", Some("https://a.com/x")), "script, not a document");
        assert!(!is_main_frame(1, "https://a.com/x", None));
    }

    #[test]
    fn data_url_redirects() {
        let (mime, body) = decode_data_url("data:application/javascript;base64,KGZ1bmN0aW9uKCl7fSkoKQ==").unwrap();
        assert_eq!(mime, "application/javascript");
        assert_eq!(body, b"(function(){})()");
        assert_eq!(decode_data_url("data:image/gif;base64,R0lGODlh").unwrap().0, "image/gif");
        for bad in [
            "https://x/",
            "data:text/html,<b>",
            "data:text/html\r\nSet-Cookie: a=b;base64,AA==",
            "data:;base64,AA==",
            "data:a/b;base64,***",
        ] {
            assert!(decode_data_url(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn cosmetic_script_escapes_css() {
        let css = "a[href=\"x\"]{display:none!important}</script>\u{2028}`${x}`\\";
        let s = cosmetic_script(css);
        let lit = serde_json::to_string(css).unwrap();
        assert!(s.contains(&lit), "CSS is embedded as a JSON string literal");
        // Everything outside the literal is the fixed template.
        let template = s.replace(&lit, "CSS");
        assert_eq!(template, cosmetic_script("\u{0}").replace(&serde_json::to_string("\u{0}").unwrap(), "CSS"));
        assert!(!template.contains("href"));
        assert!(template.starts_with("(()=>{") && template.ends_with("})();"));
    }
}
