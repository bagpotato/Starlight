//! The two UI webviews (base, overlay): transparent composition WebView2s that
//! fill the window, serve `starlight://app/`, and are the ONLY webviews with the
//! message bridge. Messages are accepted only from allowed origins.

use std::rc::Rc;
use std::sync::{Arc, RwLock};

use sl_ipc::UiLayer;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, Interface};

use super::resources::{APP_ORIGIN, DEV_ORIGIN};
use super::tile::Live;
use super::util::{get, get_string, origin_of};
use super::{HostNotice, InputTarget, Internal, Shared};

pub struct UiView {
    pub layer: UiLayer,
    pub url: String,
    pub live: Option<Live>,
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

/// A widget iframe may only load the bootstrap document of a mounted (installed, enabled)
/// package: `starlight-widget://<id>/`.
pub fn widget_frame_allowed(widgets: Option<&Arc<RwLock<sl_widgets::WidgetResources>>>, uri: &str) -> bool {
    let Some(res) = widgets else { return false };
    match sl_widgets::resource::parse_widget_uri(uri) {
        Some((id, path)) if path.is_empty() => res.read().unwrap_or_else(|p| p.into_inner()).is_mounted(&id),
        _ => false,
    }
}

/// Configures a freshly created UI controller and navigates it.
pub fn setup(
    live: &Live,
    layer: UiLayer,
    url: &str,
    dev: bool,
    env: &ICoreWebView2Environment,
    shared: &Rc<Shared>,
) -> windows::core::Result<()> {
    unsafe {
        // Transparent background: Mica (or the base layer) shows through.
        let c2: ICoreWebView2Controller2 = live.ctrl.cast()?;
        c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 0, R: 0, G: 0, B: 0 })?;

        let settings = live.wv.Settings()?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(true)?;
        // DevTools on the privileged UI only in development (STARLIGHT_DEV=1).
        let devtools = dev;
        if !dev && std::env::var_os("STARLIGHT_DEVTOOLS").is_some() {
            tracing::warn!("STARLIGHT_DEVTOOLS ignorado: requiere STARLIGHT_DEV=1");
        }
        settings.SetAreDevToolsEnabled(devtools)?;
        settings.SetAreDefaultContextMenusEnabled(devtools)?;
        if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
            s3.SetAreBrowserAcceleratorKeysEnabled(devtools)?;
        }

        let mut token = 0i64;
        let allowed = Rc::new(allowed_origins(dev));

        // ---- starlight:// resources
        live.wv.AddWebResourceRequestedFilter(&HSTRING::from("starlight://*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        // Remote requests from the privileged UI are blocked (favicons are served
        // by the host as `starlight://favicon/...`), except the Vite dev server.
        for f in ["http://*", "https://*"] {
            live.wv.AddWebResourceRequestedFilter(&HSTRING::from(f), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        }
        // Widget packages: the base layer hosts the widget cards and the overlay the gallery's
        // read-only previews (`preview-*` instances). ICoreWebView2_22 also covers requests
        // made by the (sandboxed, cross-origin) iframe documents.
        let widgets = shared.widgets.clone();
        if widgets.is_some() {
            let filter = HSTRING::from(format!("{}://*", sl_widgets::WIDGET_SCHEME));
            match live.wv.cast::<ICoreWebView2_22>() {
                Ok(wv22) => wv22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &filter,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?,
                Err(_) => live.wv.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
            }
        }
        let (s, e, w) = (shared.clone(), env.clone(), widgets.clone());
        live.wv.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let uri = get_string(|p| a.Request()?.Uri(p))?;
                    let lower = uri.to_ascii_lowercase();
                    if lower.starts_with(&format!("{}:", sl_widgets::WIDGET_SCHEME)) {
                        let method = get_string(|p| a.Request()?.Method(p)).unwrap_or_else(|_| "GET".into());
                        let r = match &w {
                            Some(res) => res.read().unwrap_or_else(|p| p.into_inner()).resolve(&method, &uri),
                            None => sl_widgets::WidgetResources::new().resolve(&method, &uri),
                        };
                        tracing::debug!(%uri, %method, status = r.status, "recurso de widget");
                        let stream = SHCreateMemStream(Some(&r.body));
                        let resp = e.CreateWebResourceResponse(
                            stream.as_ref(),
                            i32::from(r.status),
                            &HSTRING::from(r.reason),
                            &HSTRING::from(r.headers_string()),
                        )?;
                        a.SetResponse(&resp)?;
                        return Ok(());
                    }
                    if lower.starts_with("http://") || lower.starts_with("https://") {
                        if dev && origin_of(&uri) == DEV_ORIGIN {
                            return Ok(()); // Vite dev server
                        }
                        tracing::warn!(?layer, %uri, "petición remota de la UI bloqueada");
                        let resp = e.CreateWebResourceResponse(
                            None,
                            403,
                            &HSTRING::from("Forbidden"),
                            &HSTRING::from("X-Content-Type-Options: nosniff"),
                        )?;
                        a.SetResponse(&resp)?;
                        return Ok(());
                    }
                    let range = get_string(|p| a.Request()?.Headers()?.GetHeader(&HSTRING::from("Range"), p)).ok();
                    let served = s.resources.serve_with_range(&uri, range.as_deref());
                    let stream = SHCreateMemStream(Some(&served.body));
                    let headers = served.headers();
                    let reason = match served.status {
                        200 => "OK",
                        206 => "Partial Content",
                        416 => "Range Not Satisfiable",
                        _ => "Not Found",
                    };
                    let resp = e.CreateWebResourceResponse(
                        stream.as_ref(),
                        served.status,
                        &HSTRING::from(reason),
                        &HSTRING::from(headers),
                    )?;
                    a.SetResponse(&resp)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- the bridge, with origin check
        let (s, al) = (shared.clone(), allowed.clone());
        live.wv.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let source = get_string(|p| a.Source(p))?;
                    let origin = origin_of(&source);
                    if !al.contains(&origin) {
                        tracing::warn!(%origin, "mensaje rechazado: origen no permitido");
                        return Ok(());
                    }
                    let json = get_string(|p| a.WebMessageAsJson(p))?;
                    s.push(Internal::Notice(HostNotice::UiMessage { layer, json }));
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- the UI never leaves its origin
        let al = allowed.clone();
        live.wv.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let uri = get_string(|p| a.Uri(p))?;
                    let origin = origin_of(&uri);
                    if !al.contains(&origin) && uri != "about:blank" {
                        tracing::warn!(%uri, "navegación de la UI bloqueada");
                        a.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // No remote subframes inside the privileged UI: only its own origin and
        // local documents (`about:srcdoc` widgets, `about:blank`).
        let al = allowed.clone();
        let w = widgets.clone();
        live.wv.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let uri = get_string(|p| a.Uri(p))?;
                    let lower = uri.to_ascii_lowercase();
                    let local = lower == "about:blank" || lower == "about:srcdoc";
                    if !local && !al.contains(&origin_of(&uri)) && !widget_frame_allowed(w.as_ref(), &uri) {
                        tracing::warn!(%uri, "subframe de la UI bloqueado");
                        a.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        live.wv.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        // ---- cursor
        let s = shared.clone();
        live.cc.add_CursorChanged(
            &CursorChangedEventHandler::create(Box::new(move |_, _| {
                s.push(Internal::Notice(HostNotice::CursorChanged(InputTarget::Ui(layer))));
                Ok(())
            })),
            &mut token,
        )?;

        // ---- crash: reload the UI
        live.wv.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |sender, args| {
                let kind = match args {
                    Some(a) => get(|p| a.ProcessFailedKind(p))?,
                    None => COREWEBVIEW2_PROCESS_FAILED_KIND_UNKNOWN_PROCESS_EXITED,
                };
                tracing::error!(?layer, ?kind, "la webview de la UI ha fallado");
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    && let Some(wv) = sender
                {
                    wv.Reload()?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        live.wv.Navigate(&HSTRING::from(url))?;
    }
    Ok(())
}
