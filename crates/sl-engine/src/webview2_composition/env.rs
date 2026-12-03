//! WebView2 environment creation (user data folder, `starlight://` scheme).

use std::path::PathBuf;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2CustomSchemeRegistration, ICoreWebView2Environment,
    ICoreWebView2EnvironmentOptions,
};
use webview2_com::{
    CoreWebView2CustomSchemeRegistration, CoreWebView2EnvironmentOptions, CreateCoreWebView2EnvironmentCompletedHandler,
};
use windows::core::{HSTRING, PCWSTR};

use crate::{EngineError, Result};

/// The user's local application data folder: `%LOCALAPPDATA%` if it is an
/// absolute path, else the `FOLDERID_LocalAppData` known folder. Never the
/// (shared, world-writable) temp directory.
pub fn local_app_data() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Some(p);
    }
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from).filter(|p| p.is_absolute())
    }
}

/// `%LOCALAPPDATA%\Starlight\WebView2`
pub fn user_data_folder() -> Result<PathBuf> {
    let base = local_app_data().ok_or_else(|| {
        EngineError::new(sl_ipc::codes::INTERNAL, "no se encontró la carpeta de datos locales del usuario")
    })?;
    Ok(base.join("Starlight").join("WebView2"))
}

/// Extra Chromium switches: keep the renderer's accessibility tree on so the
/// composition-hosted pages are reachable through UI Automation.
pub const BROWSER_ARGUMENTS: &str = "--force-renderer-accessibility";

/// Creates the environment, pumping window messages until it is ready.
pub fn create_environment() -> Result<ICoreWebView2Environment> {
    let folder = user_data_folder()?;
    let _ = std::fs::create_dir_all(&folder);

    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        let scheme = CoreWebView2CustomSchemeRegistration::new("starlight".to_owned());
        scheme.set_treat_as_secure(true);
        scheme.set_has_authority_component(true);
        let scheme: ICoreWebView2CustomSchemeRegistration = scheme.into();
        // Widget packages (`starlight-widget://<id>/<path>`), served only to the base UI
        // webview by `sl_widgets::WidgetResources`; tiles get no handler for it.
        let widget = CoreWebView2CustomSchemeRegistration::new(sl_widgets::WIDGET_SCHEME.to_owned());
        widget.set_treat_as_secure(true);
        widget.set_has_authority_component(true);
        // No allowed origins: only navigations and no-cors subresources (the widget's
        // classic `<script>`, styles, images) reach the handler.
        let widget: ICoreWebView2CustomSchemeRegistration = widget.into();
        options.set_scheme_registrations(vec![Some(scheme), Some(widget)]);
        options.set_language("es-ES".to_owned());
        options.set_additional_browser_arguments(BROWSER_ARGUMENTS.to_owned());
        // Unpacked browser extensions per profile (`ICoreWebView2Profile7::AddBrowserExtension`).
        // There is no Chrome Web Store in WebView2. Extensions are per profile, so the UI
        // webviews (profile `starlight-ui`) never get any.
        options.set_are_browser_extensions_enabled(true);
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let folder = HSTRING::from(folder.as_os_str());

    let (tx, rx) = std::sync::mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |hr, env| {
            hr?;
            tx.send(env).ok();
            Ok(())
        }),
    )
    .map_err(|e| EngineError::new(sl_ipc::codes::INTERNAL, format!("no se pudo crear el entorno WebView2: {e:?}")))?;

    rx.recv()
        .ok()
        .flatten()
        .ok_or_else(|| EngineError::new(sl_ipc::codes::INTERNAL, "el entorno WebView2 llegó vacío"))
}
