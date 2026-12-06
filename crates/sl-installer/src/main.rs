//! Custom animated installer & uninstaller for Starlight (`starlight-installer.exe`).
//!
//! CLI flags:
//! * `--uninstall`          open in uninstaller mode (automatic if filename is `Uninstall.exe`)
//! * `--preview`            interactive animation preview without modifying files or registry
//! * `/S` or `--silent`     headless install/uninstall using default or `--dir <path>`
//! * `--dir <path>`         override install/uninstall target directory

#![windows_subsystem = "windows"]

mod install;
mod payload;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

use serde::{Deserialize, Serialize};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_COLOR, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2_3,
    ICoreWebView2Controller, ICoreWebView2Controller2, ICoreWebView2Environment,
    ICoreWebView2Settings3,
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, WebMessageReceivedEventHandler,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, HBRUSH, UpdateWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

const WINDOW_CLASS: PCWSTR = w!("StarlightInstallerWindow");
const WV2_BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
const WM_POST_UI: u32 = WM_APP + 1;
const DIP_W: i32 = 680;
const DIP_H: i32 = 440;
const UI_HTML: &str = include_str!("ui.html");
const INTRO_VIDEO: &[u8] = include_bytes!("../assets/intro.mp4");

#[derive(Debug, Clone)]
struct CliOptions {
    uninstall: bool,
    preview: bool,
    silent: bool,
    dir: Option<PathBuf>,
}

fn parse_cli() -> CliOptions {
    let mut uninstall = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .is_some_and(|n| n.contains("uninstall"));
    let mut preview = false;
    let mut silent = false;
    let mut dir = None;

    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let s = arg.to_string_lossy();
        match s.as_ref() {
            "--uninstall" => uninstall = true,
            "--preview" => preview = true,
            "/S" | "/s" | "--silent" => silent = true,
            "--dir" => {
                if let Some(next) = args.next() {
                    dir = Some(PathBuf::from(next));
                }
            }
            _ => {}
        }
    }

    if !preview && !uninstall {
        if let Ok(exe) = std::env::current_exe() {
            if !payload::has_embedded_payload(&exe) {
                preview = true;
            }
        }
    }

    CliOptions {
        uninstall,
        preview,
        silent,
        dir,
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum UiCommand {
    Ready,
    Drag,
    Minimize,
    Close,
    Browse {
        #[serde(rename = "currentDir")]
        current_dir: String,
    },
    Install {
        #[serde(rename = "installDir")]
        install_dir: String,
        #[serde(rename = "desktopShortcut", default)]
        desktop_shortcut: bool,
        #[serde(rename = "makeDefault", default)]
        make_default: bool,
    },
    Uninstall {
        #[serde(rename = "removeUserData", default)]
        remove_user_data: bool,
    },
    Launch {
        #[serde(rename = "installDir")]
        install_dir: String,
        #[serde(rename = "makeDefault", default)]
        make_default: bool,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum HostMessage<'a> {
    Init {
        version: &'a str,
        mode: &'a str,
        preview: bool,
        #[serde(rename = "defaultDir")]
        default_dir: String,
    },
    DirSelected {
        dir: String,
    },
    Done {
        #[serde(rename = "installDir")]
        install_dir: String,
        mode: &'a str,
    },
    Error {
        message: String,
    },
}

struct AppState {
    hwnd: HWND,
    cli: CliOptions,
    webview: Option<ICoreWebView2>,
    controller: Option<ICoreWebView2Controller>,
    outbound: Arc<Mutex<VecDeque<String>>>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<RefCell<AppState>>>> = const { RefCell::new(None) };
}

fn queue_json(hwnd: HWND, queue: &Arc<Mutex<VecDeque<String>>>, json: String) {
    if let Ok(mut q) = queue.lock() {
        q.push_back(json);
    }
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_POST_UI, WPARAM(0), LPARAM(0));
    }
}

fn flush_outbound(state: &AppState) {
    let Some(wv) = &state.webview else { return };
    let items: Vec<String> = match state.outbound.lock() {
        Ok(mut q) => q.drain(..).collect(),
        Err(_) => return,
    };
    for json in items {
        let wide = HSTRING::from(json);
        let _ = unsafe { wv.PostWebMessageAsJson(&wide) };
    }
}

fn emit_message<T: Serialize>(hwnd: HWND, queue: &Arc<Mutex<VecDeque<String>>>, msg: &T) {
    if let Ok(json) = serde_json::to_string(msg) {
        queue_json(hwnd, queue, json);
    }
}

fn create_installer_window(cli: &CliOptions) -> windows::core::Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let bg_brush: HBRUSH = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x00E8_F1F4)); // BGR for #F4F1E8
        let h_icon = LoadIconW(Some(instance), PCWSTR(1 as *const u16)).unwrap_or_default();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hIcon: h_icon,
            hIconSm: h_icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: bg_brush,
            lpszClassName: WINDOW_CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(windows::core::Error::from_thread());
        }

        let dpi = GetDpiForSystem().max(96) as i32;
        let width = (DIP_W * dpi) / 96;
        let height = (DIP_H * dpi) / 96;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let x = ((screen_w - width) / 2).max(0);
        let y = ((screen_h - height) / 2).max(0);

        let title = if cli.uninstall {
            w!("Desinstalar Starlight")
        } else {
            w!("Instalador de Starlight")
        };

        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            WINDOW_CLASS,
            title,
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )?;

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const c_void,
            std::mem::size_of_val(&corner) as u32,
        );

        Ok(hwnd)
    }
}

fn init_webview2(state_rc: &Rc<RefCell<AppState>>) -> windows::core::Result<()> {
    let hwnd = state_rc.borrow().hwnd;
    let user_data = std::env::temp_dir().join("StarlightInstallerWV2");
    let _ = std::fs::create_dir_all(&user_data);
    let folder_w = HSTRING::from(user_data.as_os_str());
    let options: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2EnvironmentOptions =
        CoreWebView2EnvironmentOptions::default().into();

    let (tx_env, rx_env) = std::sync::mpsc::channel::<ICoreWebView2Environment>();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder_w, &options, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |hr, env| {
            hr?;
            if let Some(e) = env {
                let _ = tx_env.send(e);
            }
            Ok(())
        }),
    )
    .map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;

    let env = rx_env
        .recv()
        .map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;

    let (tx_ctrl, rx_ctrl) = std::sync::mpsc::channel::<ICoreWebView2Controller>();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env.CreateCoreWebView2Controller(hwnd, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |hr, ctrl| {
            hr?;
            if let Some(c) = ctrl {
                let _ = tx_ctrl.send(c);
            }
            Ok(())
        }),
    )
    .map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;

    let ctrl = rx_ctrl
        .recv()
        .map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;

    unsafe {
        if let Ok(c2) = ctrl.cast::<ICoreWebView2Controller2>() {
            let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 244,
                G: 241,
                B: 232,
            });
        }
        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &mut rect);
        ctrl.SetBounds(rect)?;
        ctrl.SetIsVisible(true)?;

        let wv = ctrl.CoreWebView2()?;
        let settings = wv.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsWebMessageEnabled(true)?;
        if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
            let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
        }

        let state_weak = Rc::downgrade(state_rc);
        let mut token = 0i64;
        wv.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut raw = PWSTR::null();
                    if a.WebMessageAsJson(&mut raw).is_ok() && !raw.is_null() {
                        let json = raw.to_string().unwrap_or_default();
                        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const _));
                        if let Some(rc) = state_weak.upgrade() {
                            handle_ui_command(&rc, &json);
                        }
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        let html_path = user_data.join("www").join("index.html");
        let www_dir = html_path.parent().expect("www dir");
        let _ = std::fs::create_dir_all(www_dir);
        let _ = std::fs::write(&html_path, UI_HTML);
        let video_path = www_dir.join("intro.mp4");
        let _ = std::fs::write(&video_path, INTRO_VIDEO);

        let wv3: ICoreWebView2_3 = wv.cast()?;
        let www_w = HSTRING::from(www_dir.as_os_str());
        wv3.SetVirtualHostNameToFolderMapping(
            w!("installer.starlight.local"),
            &www_w,
            COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
        )?;
        wv.Navigate(w!("https://installer.starlight.local/index.html"))?;

        let mut st = state_rc.borrow_mut();
        st.webview = Some(wv);
        st.controller = Some(ctrl);
        flush_outbound(&st);
    }

    Ok(())
}

fn handle_ui_command(state_rc: &Rc<RefCell<AppState>>, raw_json: &str) {
    let Ok(cmd) = serde_json::from_str::<UiCommand>(raw_json) else {
        return;
    };

    let (hwnd, cli, queue) = {
        let st = state_rc.borrow();
        (st.hwnd, st.cli.clone(), st.outbound.clone())
    };

    match cmd {
        UiCommand::Ready => {
            let default_dir = cli
                .dir
                .clone()
                .unwrap_or_else(install::default_install_dir)
                .to_string_lossy()
                .into_owned();
            emit_message(
                hwnd,
                &queue,
                &HostMessage::Init {
                    version: env!("CARGO_PKG_VERSION"),
                    mode: if cli.uninstall { "uninstall" } else { "install" },
                    preview: cli.preview,
                    default_dir,
                },
            );
        }
        UiCommand::Drag => unsafe {
            let _ = ReleaseCapture();
            SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
        },
        UiCommand::Minimize => unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        },
        UiCommand::Close => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        },
        UiCommand::Browse { current_dir } => {
            let initial = PathBuf::from(current_dir);
            if let Some(chosen) = install::pick_folder(hwnd, &initial) {
                emit_message(
                    hwnd,
                    &queue,
                    &HostMessage::DirSelected {
                        dir: chosen.to_string_lossy().into_owned(),
                    },
                );
            }
        }
        UiCommand::Install {
            install_dir,
            desktop_shortcut,
            make_default,
        } => {
            let resolved_dir = if install_dir.trim().is_empty() {
                cli.dir.clone().unwrap_or_else(install::default_install_dir)
            } else {
                PathBuf::from(install_dir)
            };
            let opts = install::InstallOptions {
                install_dir: resolved_dir,
                desktop_shortcut,
                make_default,
                preview: cli.preview,
            };
            let hwnd_raw = hwnd.0 as usize;
            thread::spawn(move || {
                let target_hwnd = HWND(hwnd_raw as *mut c_void);
                let result = install::run_install(opts.clone(), |ev| {
                    emit_message(target_hwnd, &queue, &ev);
                });
                match result {
                    Ok(dest) => emit_message(
                        target_hwnd,
                        &queue,
                        &HostMessage::Done {
                            install_dir: dest.to_string_lossy().into_owned(),
                            mode: "install",
                        },
                    ),
                    Err(e) => emit_message(
                        target_hwnd,
                        &queue,
                        &HostMessage::Error {
                            message: format!("{e:#}"),
                        },
                    ),
                }
            });
        }
        UiCommand::Uninstall { remove_user_data } => {
            let target = cli
                .dir
                .clone()
                .or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)))
                .unwrap_or_else(install::default_install_dir);
            let hwnd_raw = hwnd.0 as usize;
            thread::spawn(move || {
                let target_hwnd = HWND(hwnd_raw as *mut c_void);
                let result = install::run_uninstall(&target, remove_user_data, |ev| {
                    emit_message(target_hwnd, &queue, &ev);
                });
                match result {
                    Ok(()) => emit_message(
                        target_hwnd,
                        &queue,
                        &HostMessage::Done {
                            install_dir: target.to_string_lossy().into_owned(),
                            mode: "uninstall",
                        },
                    ),
                    Err(e) => emit_message(
                        target_hwnd,
                        &queue,
                        &HostMessage::Error {
                            message: format!("{e:#}"),
                        },
                    ),
                }
            });
        }
        UiCommand::Launch {
            install_dir,
            make_default,
        } => {
            let dir = if install_dir.trim().is_empty() {
                cli.dir.clone().unwrap_or_else(install::default_install_dir)
            } else {
                PathBuf::from(install_dir)
            };
            let _ = install::launch_starlight(&dir, make_default, cli.preview);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            STATE.with(|cell| {
                if let Some(rc) = cell.borrow().as_ref() {
                    if let Some(ctrl) = &rc.borrow().controller {
                        let mut rect = RECT::default();
                        unsafe {
                            let _ = GetClientRect(hwnd, &mut rect);
                            let _ = ctrl.SetBounds(rect);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_POST_UI => {
            STATE.with(|cell| {
                if let Some(rc) = cell.borrow().as_ref() {
                    flush_outbound(&rc.borrow());
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn offer_webview2_download() {
    let res = unsafe {
        MessageBoxW(
            None,
            w!("Starlight necesita Microsoft Edge WebView2 Runtime.\n\n¿Abrir la descarga oficial de Microsoft?"),
            w!("Instalador de Starlight"),
            MB_YESNO | MB_ICONEXCLAMATION,
        )
    };
    if res == IDYES {
        let url = HSTRING::from(WV2_BOOTSTRAPPER_URL);
        unsafe {
            ShellExecuteW(None, w!("open"), &url, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        }
    }
}

fn main() {
    let cli = parse_cli();

    if cli.silent {
        let target = cli.dir.clone().unwrap_or_else(install::default_install_dir);
        let res = if cli.uninstall {
            let dir = cli
                .dir
                .clone()
                .or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)))
                .unwrap_or(target);
            install::run_uninstall(&dir, false, |_| {})
        } else {
            install::run_install(
                install::InstallOptions {
                    install_dir: target,
                    desktop_shortcut: false,
                    make_default: false,
                    preview: cli.preview,
                },
                |_| {},
            )
            .map(|_| ())
        };
        if res.is_err() {
            std::process::exit(1);
        }
        return;
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }

    let Ok(hwnd) = create_installer_window(&cli) else {
        std::process::exit(1);
    };

    let state_rc = Rc::new(RefCell::new(AppState {
        hwnd,
        cli,
        webview: None,
        controller: None,
        outbound: Arc::new(Mutex::new(VecDeque::new())),
    }));
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(state_rc.clone());
    });

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
    }

    if init_webview2(&state_rc).is_err() {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        offer_webview2_download();
        std::process::exit(2);
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    STATE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}
