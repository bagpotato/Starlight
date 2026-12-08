//! The two privileged UI webviews (base and overlay) and their IPC channel.
//!
//! The UI is written against WebView2's `window.chrome.webview` (`postMessage`,
//! `addEventListener('message')`). A user script, injected only into the *top*
//! frame of the UI pages, provides the same object on top of WebKit's
//! `window.webkit.messageHandlers.starlight`, so the UI runs unchanged.
//!
//! Hardening:
//! * Every message carries a random per-run token known only to the injected
//!   script's closure; widget iframes (cross-origin `starlight-widget://`) can reach
//!   `window.webkit.messageHandlers` but not the token, so their messages are dropped.
//! * The host also checks that the webview is showing an allowed UI origin.
//! * The UI may only navigate inside its own origin; new windows are refused.
//! * Host -> UI messages go through `window.__starlightDeliver`, a non-writable
//!   property of the top frame.

use std::rc::Rc;

use sl_ipc::UiLayer;
use webkit6::prelude::*;
use webkit6::{gdk, glib};

use super::layers;
use super::{Internal, Shared};
use crate::host::HostNotice;
use crate::policy::origin_of;
use crate::resources::{APP_ORIGIN, DEV_ORIGIN};

/// Name of the script message handler.
const HANDLER: &str = "starlight";

pub struct UiView {
    pub layer: UiLayer,
    pub view: webkit6::WebView,
}

/// Origins allowed to talk to the host.
pub fn allowed_origins(dev: bool) -> Vec<String> {
    let mut v = vec![APP_ORIGIN.to_owned()];
    if dev {
        v.push(DEV_ORIGIN.to_owned());
    }
    v
}

pub fn ui_url(layer: UiLayer, dev: bool) -> String {
    let page = match layer {
        UiLayer::Base => "base.html",
        UiLayer::Overlay => "overlay.html",
    };
    if dev { format!("{DEV_ORIGIN}/{page}") } else { format!("{APP_ORIGIN}/{page}") }
}

/// The `window.chrome.webview` shim. `token` and `origins` are embedded as JSON
/// literals (no character of them can end the string or the script).
pub fn shim_script(token: &str, origins: &[String]) -> String {
    let token = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into());
    let origins = serde_json::to_string(origins).unwrap_or_else(|_| "[]".into());
    let ratio_prefix = serde_json::to_string(RATIO_PREFIX).unwrap_or_default();
    format!(
        r#"(() => {{
  "use strict";
  const origin = location.protocol + "//" + location.host;
  if (!{origins}.includes(origin)) return;
  const handler = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.{HANDLER};
  if (!handler) return;
  const token = {token};
  const RATIO_PREFIX = {ratio_prefix};
  const listeners = new Set();
  const post = handler.postMessage.bind(handler);
  const webview = Object.freeze({{
    postMessage(message) {{ post(token + "\n" + JSON.stringify(message)); }},
    addEventListener(type, fn) {{ if (type === "message" && typeof fn === "function") listeners.add(fn); }},
    removeEventListener(type, fn) {{ if (type === "message") listeners.delete(fn); }},
  }});
  Object.defineProperty(window, "__starlightDeliver", {{
    value: (data) => {{
      const event = {{ data }};
      for (const fn of Array.from(listeners)) {{
        try {{ fn(event); }} catch (e) {{ console.error(e); }}
      }}
    }},
    writable: false, configurable: false, enumerable: false,
  }});
  // GTK px per CSS px: WebKitGTK zooms by the monitor's DPI (see layers::css_scale).
  let lastRatio = 0;
  const reportRatio = () => {{
    const r = window.devicePixelRatio || 1;
    if (r !== lastRatio) {{ lastRatio = r; post(token + "\n" + RATIO_PREFIX + r); }}
  }};
  reportRatio();
  window.addEventListener("resize", reportRatio);
  const chrome = window.chrome || {{}};
  Object.defineProperty(chrome, "webview", {{ value: webview, writable: false, configurable: false }});
  if (!window.chrome) Object.defineProperty(window, "chrome", {{ value: chrome, writable: false, configurable: false }});
}})();"#
    )
}

/// Internal message (not JSON): `<prefix><devicePixelRatio>`.
pub const RATIO_PREFIX: &str = "@ratio ";

/// GTK px per CSS px from a ratio report and the widget's scale factor.
pub fn parse_ratio(msg: &str, widget_scale: i32) -> Option<f64> {
    let r: f64 = msg.strip_prefix(RATIO_PREFIX)?.trim().parse().ok()?;
    (r.is_finite() && r > 0.0).then(|| r / f64::from(widget_scale.max(1)))
}

/// Splits `token\njson` and checks the token (constant-time compare).
pub fn unwrap_message<'a>(raw: &'a str, token: &str) -> Option<&'a str> {
    let (t, json) = raw.split_once('\n')?;
    let (a, b) = (t.as_bytes(), token.as_bytes());
    if a.len() != b.len() || a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) != 0 {
        return None;
    }
    Some(json)
}

/// Navigations the UI itself may perform: its own origin (top frame), widget
/// iframes, and inert local documents.
fn ui_navigation_allowed(uri: &str, allowed: &[String]) -> bool {
    let lower = uri.to_ascii_lowercase();
    if lower.starts_with(&format!("{}://", sl_widgets::WIDGET_SCHEME))
        || lower == "about:blank"
        || lower == "about:srcdoc"
        || lower.starts_with("blob:starlight://")
        || lower.starts_with("data:")
    {
        return true;
    }
    allowed.iter().any(|o| origin_of(uri) == *o)
}

/// Creates one UI webview (not yet loaded).
pub fn create(
    layer: UiLayer,
    dev: bool,
    ctx: &webkit6::WebContext,
    session: &webkit6::NetworkSession,
    shared: &Rc<Shared>,
) -> UiView {
    let allowed = allowed_origins(dev);
    let ucm = webkit6::UserContentManager::new();
    ucm.add_script(&webkit6::UserScript::new(
        &shim_script(&shared.token, &allowed),
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[],
        &[],
    ));
    if !ucm.register_script_message_handler(HANDLER, None) {
        tracing::error!(?layer, "no se pudo registrar el canal IPC de la UI");
    }

    let settings = webkit6::Settings::new();
    settings.set_enable_developer_extras(dev);
    settings.set_javascript_can_access_clipboard(false);
    settings.set_enable_back_forward_navigation_gestures(false);
    settings.set_enable_webgl(true);
    settings.set_enable_media(true);

    // The overlay only takes input inside its hit regions (see `layers`).
    let builder = match layer {
        UiLayer::Overlay => glib::Object::builder_with_type(layers::hit_web_view_type()),
        UiLayer::Base => glib::Object::builder_with_type(webkit6::WebView::static_type()),
    };
    let view: webkit6::WebView = builder
        .property("web-context", ctx)
        .property("network-session", session)
        .property("user-content-manager", &ucm)
        .property("settings", &settings)
        .build()
        .downcast()
        .expect("StarlightHitWebView deriva de WebKitWebView");
    view.set_background_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
    view.set_hexpand(true);
    view.set_vexpand(true);
    view.add_css_class("sl-ui");

    // ---- IPC: page -> host
    let weak = view.downgrade();
    let s = Rc::downgrade(shared);
    let allowed_rx = allowed.clone();
    ucm.connect_script_message_received(Some(HANDLER), move |_, value| {
        let (Some(shared), Some(view)) = (s.upgrade(), weak.upgrade()) else { return };
        let origin = view.uri().map(|u| origin_of(&u)).unwrap_or_default();
        if !allowed_rx.contains(&origin) {
            tracing::warn!(?layer, %origin, "mensaje IPC de un origen no permitido");
            return;
        }
        let raw = value.to_str();
        match unwrap_message(&raw, &shared.token) {
            Some(msg) if msg.starts_with(RATIO_PREFIX) => {
                if layer == UiLayer::Base
                    && let Some(k) = parse_ratio(msg, view.scale_factor())
                    && super::layers::set_css_scale(k)
                {
                    tracing::info!(escala = k, "px GTK por px CSS de la UI");
                    shared.push(Internal::CssScaleChanged);
                }
            }
            Some(json) => shared.push(Internal::Notice(HostNotice::UiMessage { layer, json: json.to_owned() })),
            None => tracing::warn!(?layer, "mensaje IPC sin token válido (¿iframe?) descartado"),
        }
    });

    // ---- navigation policy: stay inside the UI
    let allowed_nav = allowed.clone();
    view.connect_decide_policy(move |_, decision, kind| {
        use webkit6::PolicyDecisionType as T;
        match kind {
            T::NavigationAction => {
                let uri = decision
                    .downcast_ref::<webkit6::NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action())
                    .and_then(|a| a.request())
                    .and_then(|r| r.uri())
                    .map(|u| u.to_string())
                    .unwrap_or_default();
                if ui_navigation_allowed(&uri, &allowed_nav) {
                    decision.use_();
                } else {
                    tracing::warn!(?layer, %uri, "navegación de la UI bloqueada");
                    decision.ignore();
                }
                true
            }
            T::NewWindowAction => {
                decision.ignore();
                true
            }
            _ => false,
        }
    });
    view.connect_create(|_, _| None);
    // No native context menu on the privileged UI (except while developing).
    view.connect_context_menu(move |_, _, _| !dev);
    view.connect_permission_request(|_, req| {
        req.deny();
        true
    });
    view.connect_web_process_terminated(move |v, reason| {
        tracing::error!(?layer, ?reason, "el proceso web de la UI terminó; recargando");
        v.reload();
    });
    UiView { layer, view }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_reports() {
        assert_eq!(parse_ratio("@ratio 2", 1), Some(2.0));
        assert_eq!(parse_ratio("@ratio 2", 2), Some(1.0));
        assert_eq!(parse_ratio("@ratio x", 1), None);
        assert_eq!(parse_ratio("@ratio -1", 1), None);
        assert_eq!(parse_ratio("{\"kind\":1}", 1), None);
    }

    #[test]
    fn token_check() {
        assert_eq!(unwrap_message("abc\n{\"a\":1}", "abc"), Some("{\"a\":1}"));
        assert_eq!(unwrap_message("abd\n{}", "abc"), None);
        assert_eq!(unwrap_message("ab\n{}", "abc"), None);
        assert_eq!(unwrap_message("{}", "abc"), None);
    }

    #[test]
    fn ui_navigation_policy() {
        let allowed = allowed_origins(false);
        assert!(ui_navigation_allowed("starlight://app/overlay.html", &allowed));
        assert!(ui_navigation_allowed("starlight-widget://weather/", &allowed));
        assert!(ui_navigation_allowed("about:blank", &allowed));
        assert!(!ui_navigation_allowed("https://evil.example/", &allowed));
        assert!(!ui_navigation_allowed("http://localhost:5173/base.html", &allowed));
        assert!(ui_navigation_allowed("http://localhost:5173/base.html", &allowed_origins(true)));
        assert!(!ui_navigation_allowed("file:///etc/passwd", &allowed));
    }

    #[test]
    fn shim_embeds_literals_safely() {
        let s = shim_script("t\"</script>", &allowed_origins(false));
        assert!(s.contains(r#"const token = "t\"</script>";"#));
        assert!(s.contains(r#"["starlight://app"]"#));
    }
}
