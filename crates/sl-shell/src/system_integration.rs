//! Windows system integration (PLAN.md §7 "Sistema").
//!
//! * **Default browser registration** — per user (HKCU only, no admin): ProgID
//!   `StarlightHTML`, `Software\Clients\StartMenuInternet\Starlight` with
//!   `Capabilities` (http, https, .htm, .html; mailto optional) and
//!   `RegisteredApplications`. Windows 10/11 do not allow choosing the default
//!   programmatically, so `--make-default` opens
//!   `ms-settings:defaultapps?registeredAppUser=Starlight`.
//! * **Command line** — `starlight.exe <url>` (or `--single-argument <url>`, the
//!   form the registry uses so a URL can never inject flags) opens a new card.
//!   One instance per session (named mutex); a second launch forwards its
//!   commands to the first through `WM_COPYDATA` and exits. Only `http(s)` URLs
//!   are accepted, on both ends.
//! * **Taskbar** — explicit AppUserModelID and Jump List tasks "Nueva tarjeta"
//!   (`--new-card`) and "Espacio privado" (`--private-space`).
//! * **Install / uninstall hooks** — `--register`, `--unregister` (registry +
//!   Jump List), `--make-default`; each exits after doing its job.
//!
//! The app consumes forwarded commands with [`set_command_handler`] (or
//! [`take_pending_commands`]); see docs/contract-changes.md for the IPC event.
//! `STARLIGHT_MULTI_INSTANCE=1` disables the single-instance lock (tests/dev).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegSetKeyValueW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowExW, FindWindowW,
    HWND_MESSAGE, IsIconic, RegisterClassW, SMTO_ABORTIFHUNG, SW_RESTORE, SendMessageTimeoutW,
    SetForegroundWindow, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSW,
};
use windows::core::{BOOL, GUID, HRESULT, HSTRING, Interface, PCWSTR, w};

pub const APP_NAME: &str = "Starlight";
pub const PROG_ID: &str = "StarlightHTML";
pub const APP_USER_MODEL_ID: &str = "Starlight.Browser";
pub const CLIENT_KEY: &str = r"Software\Clients\StartMenuInternet\Starlight";
pub const DEFAULT_APPS_URI: &str = "ms-settings:defaultapps?registeredAppUser=Starlight";
const CAPABILITIES_KEY: &str = r"Software\Clients\StartMenuInternet\Starlight\Capabilities";
const MUTEX_NAME: PCWSTR = w!("Local\\Starlight.SingleInstance");
const SINK_CLASS: PCWSTR = w!("StarlightInstanceSink");
/// `dwData` tag of our `WM_COPYDATA` ("SLCM").
const COPYDATA_MAGIC: usize = 0x534C_434D;
const MAX_COPYDATA: usize = 32 * 1024;
const MAX_COMMANDS: usize = 16;
const MAX_URL: usize = 8 * 1024;
const LAUNCHER_EXE: &str = "Starlight.exe";

// ───────────────────────────── command line ─────────────────────────────

/// What a (possibly forwarded) launch asks the running browser to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchCommand {
    OpenUrl(String),
    NewCard,
    PrivateSpace,
}

#[derive(Debug, PartialEq, Eq)]
enum Cli {
    Register,
    Unregister,
    MakeDefault,
    Run(Vec<LaunchCommand>),
}

/// `raw_tail` = the raw command line after `--single-argument ` (if present),
/// which is taken verbatim as one URL.
fn parse_cli(args: &[String], raw_tail: Option<&str>) -> Cli {
    let mut cmds = Vec::new();
    for a in args {
        match a.as_str() {
            "--register" => return Cli::Register,
            "--unregister" => return Cli::Unregister,
            "--make-default" => return Cli::MakeDefault,
            "--new-card" => cmds.push(LaunchCommand::NewCard),
            "--private-space" => cmds.push(LaunchCommand::PrivateSpace),
            "--single-argument" => {
                if let Some(u) = raw_tail.and_then(validate_url) {
                    cmds.push(LaunchCommand::OpenUrl(u));
                } else if let Some(raw) = raw_tail {
                    tracing::warn!("argumento ignorado (solo http/https): {raw:.120}");
                }
                break;
            }
            s if s.starts_with('-') => {}
            s => {
                if let Some(u) = validate_url(s) {
                    cmds.push(LaunchCommand::OpenUrl(u));
                } else {
                    tracing::warn!("argumento ignorado (solo http/https): {s:.120}");
                }
            }
        }
        if cmds.len() >= MAX_COMMANDS {
            break;
        }
    }
    Cli::Run(cmds)
}

fn single_argument_tail(raw: &str) -> Option<&str> {
    let i = raw.find(" --single-argument ")?;
    Some(raw[i + " --single-argument ".len()..].trim())
}

/// Accepts only `http://host…` / `https://host…` (scheme case-insensitive,
/// lower-cased), no whitespace/control characters, no userinfo, bounded length.
/// Surrounding quotes are stripped. The bridge validates again on `tile.create`.
pub fn validate_url(s: &str) -> Option<String> {
    let s = s.trim().trim_matches('"').trim();
    if s.is_empty() || s.len() > MAX_URL || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest) = s.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    Some(format!("{scheme}://{rest}"))
}

/// Wire format inside `WM_COPYDATA`: UTF-8, one command per line
/// (`open <url>`, `new-card`, `private-space`).
fn encode_commands(cmds: &[LaunchCommand]) -> Vec<u8> {
    let mut out = String::new();
    for c in cmds.iter().take(MAX_COMMANDS) {
        match c {
            LaunchCommand::OpenUrl(u) => {
                out.push_str("open ");
                out.push_str(u);
            }
            LaunchCommand::NewCard => out.push_str("new-card"),
            LaunchCommand::PrivateSpace => out.push_str("private-space"),
        }
        out.push('\n');
    }
    out.into_bytes()
}

fn decode_commands(bytes: &[u8]) -> Vec<LaunchCommand> {
    if bytes.len() > MAX_COPYDATA {
        return vec![];
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return vec![];
    };
    text.lines()
        .filter_map(|l| match l {
            "new-card" => Some(LaunchCommand::NewCard),
            "private-space" => Some(LaunchCommand::PrivateSpace),
            _ => l
                .strip_prefix("open ")
                .and_then(validate_url)
                .map(LaunchCommand::OpenUrl),
        })
        .take(MAX_COMMANDS)
        .collect()
}

// ───────────────────────────── registry ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegValue {
    Str(String),
    Dword(u32),
}

/// HKCU-relative registry writes. The real implementation is [`HkcuRegistry`];
/// tests use an in-memory fake and never touch the real registry.
pub trait Registry {
    /// Creates `key` if needed and sets `name` (`""` = default value).
    fn set(&mut self, key: &str, name: &str, value: RegValue) -> io::Result<()>;
    /// Deletes `key` and everything below it (missing = ok).
    fn delete_tree(&mut self, key: &str) -> io::Result<()>;
    /// Deletes one value (missing = ok).
    fn delete_value(&mut self, key: &str, name: &str) -> io::Result<()>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RegOptions {
    /// Also offer Starlight for `mailto:` (off: the shell only opens http/https).
    pub mailto: bool,
}

const FILE_TYPES: [&str; 2] = [".htm", ".html"];

/// Writes the per-user registration pointing at `exe` (the launcher).
pub fn register(reg: &mut dyn Registry, exe: &Path, opts: RegOptions) -> io::Result<()> {
    let exe = exe.display().to_string();
    let icon = format!("\"{exe}\",0");
    let open = format!("\"{exe}\" --single-argument %1");
    let s = |v: &str| RegValue::Str(v.to_owned());
    let desc = "Navegador en tarjetas sobre un lienzo";

    // ProgID
    let pid = format!(r"Software\Classes\{PROG_ID}");
    reg.set(&pid, "", s("Starlight HTML Document"))?;
    reg.set(&pid, "FriendlyTypeName", s("Starlight HTML Document"))?;
    reg.set(&pid, "AppUserModelID", s(APP_USER_MODEL_ID))?;
    reg.set(
        &format!(r"{pid}\Application"),
        "ApplicationName",
        s(APP_NAME),
    )?;
    reg.set(
        &format!(r"{pid}\Application"),
        "ApplicationDescription",
        s(desc),
    )?;
    reg.set(&format!(r"{pid}\Application"), "ApplicationIcon", s(&icon))?;
    reg.set(
        &format!(r"{pid}\Application"),
        "AppUserModelID",
        s(APP_USER_MODEL_ID),
    )?;
    reg.set(&format!(r"{pid}\DefaultIcon"), "", s(&icon))?;
    reg.set(&format!(r"{pid}\shell\open\command"), "", s(&open))?;

    // StartMenuInternet client + capabilities
    reg.set(CLIENT_KEY, "", s(APP_NAME))?;
    reg.set(&format!(r"{CLIENT_KEY}\DefaultIcon"), "", s(&icon))?;
    reg.set(
        &format!(r"{CLIENT_KEY}\shell\open\command"),
        "",
        s(&format!("\"{exe}\"")),
    )?;
    reg.set(
        &format!(r"{CLIENT_KEY}\InstallInfo"),
        "IconsVisible",
        RegValue::Dword(1),
    )?;
    reg.set(CAPABILITIES_KEY, "ApplicationName", s(APP_NAME))?;
    reg.set(CAPABILITIES_KEY, "ApplicationDescription", s(desc))?;
    reg.set(CAPABILITIES_KEY, "ApplicationIcon", s(&icon))?;
    reg.set(
        &format!(r"{CAPABILITIES_KEY}\StartMenu"),
        "StartMenuInternet",
        s(APP_NAME),
    )?;
    for ext in FILE_TYPES {
        reg.set(
            &format!(r"{CAPABILITIES_KEY}\FileAssociations"),
            ext,
            s(PROG_ID),
        )?;
        reg.set(
            &format!(r"Software\Classes\{ext}\OpenWithProgids"),
            PROG_ID,
            s(""),
        )?;
    }
    let mut schemes = vec!["http", "https"];
    if opts.mailto {
        schemes.push("mailto");
    }
    for scheme in schemes {
        reg.set(
            &format!(r"{CAPABILITIES_KEY}\URLAssociations"),
            scheme,
            s(PROG_ID),
        )?;
    }

    reg.set(
        r"Software\RegisteredApplications",
        APP_NAME,
        s(CAPABILITIES_KEY),
    )?;
    Ok(())
}

/// Removes everything [`register`] wrote (and nothing else).
pub fn unregister(reg: &mut dyn Registry) -> io::Result<()> {
    reg.delete_value(r"Software\RegisteredApplications", APP_NAME)?;
    reg.delete_tree(CLIENT_KEY)?;
    reg.delete_tree(&format!(r"Software\Classes\{PROG_ID}"))?;
    for ext in FILE_TYPES {
        reg.delete_value(&format!(r"Software\Classes\{ext}\OpenWithProgids"), PROG_ID)?;
    }
    Ok(())
}

pub struct HkcuRegistry;

fn win32(code: windows::Win32::Foundation::WIN32_ERROR, missing_ok: bool) -> io::Result<()> {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    if code.0 == 0 || (missing_ok && code.0 == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code.0 as i32))
    }
}

impl Registry for HkcuRegistry {
    fn set(&mut self, key: &str, name: &str, value: RegValue) -> io::Result<()> {
        let (k, n) = (HSTRING::from(key), HSTRING::from(name));
        let code = match value {
            RegValue::Str(s) => {
                let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
                unsafe {
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        &k,
                        &n,
                        REG_SZ.0,
                        Some(wide.as_ptr().cast()),
                        (wide.len() * 2) as u32,
                    )
                }
            }
            RegValue::Dword(d) => unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &k,
                    &n,
                    REG_DWORD.0,
                    Some((&d as *const u32).cast()),
                    4,
                )
            },
        };
        win32(code, false)
    }

    fn delete_tree(&mut self, key: &str) -> io::Result<()> {
        win32(
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) },
            true,
        )
    }

    fn delete_value(&mut self, key: &str, name: &str) -> io::Result<()> {
        win32(
            unsafe {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
            },
            true,
        )
    }
}

/// The exe the registry, shortcuts and Jump List should start: the launcher
/// stub (`<install>\Starlight.exe`) when running from `<install>\app-<v>\`, so
/// paths survive updates; otherwise this exe (dev builds, portable copies).
fn command_exe(exe: &Path, is_file: impl Fn(&Path) -> bool) -> PathBuf {
    if let Some(dir) = exe.parent()
        && dir
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("app-"))
        && let Some(root) = dir.parent()
    {
        let launcher = root.join(LAUNCHER_EXE);
        if is_file(&launcher) {
            return launcher;
        }
    }
    exe.to_path_buf()
}

fn this_command_exe() -> io::Result<PathBuf> {
    Ok(command_exe(&std::env::current_exe()?, Path::is_file))
}

// ───────────────────────────── Win32 helpers ─────────────────────────────

windows_core::link!("kernel32.dll" "system" fn CreateMutexW(attrs: *const c_void, initial_owner: BOOL, name: PCWSTR) -> HANDLE);
windows_core::link!("kernel32.dll" "system" fn GetCommandLineW() -> PCWSTR);
windows_core::link!("shell32.dll" "system" fn SetCurrentProcessExplicitAppUserModelID(id: PCWSTR) -> HRESULT);
windows_core::link!("shell32.dll" "system" fn SHChangeNotify(event: i32, flags: u32, a: *const c_void, b: *const c_void));
windows_core::link!("shell32.dll" "system" fn ShellExecuteW(hwnd: HWND, op: PCWSTR, file: PCWSTR, params: PCWSTR, dir: PCWSTR, show: i32) -> isize);
windows_core::link!("ole32.dll" "system" fn CoInitializeEx(reserved: *const c_void, coinit: u32) -> HRESULT);
windows_core::link!("ole32.dll" "system" fn CoUninitialize());
windows_core::link!("ole32.dll" "system" fn CoCreateInstance(clsid: *const GUID, outer: *mut c_void, ctx: u32, iid: *const GUID, out: *mut *mut c_void) -> HRESULT);

#[repr(C)]
struct CopyDataStruct {
    dw_data: usize,
    cb_data: u32,
    lp_data: *const c_void,
}

fn raw_command_line() -> Option<String> {
    unsafe {
        let p = GetCommandLineW();
        if p.is_null() {
            None
        } else {
            p.to_string().ok()
        }
    }
}

/// Opens Windows' Default Apps page for Starlight.
pub fn open_default_apps_settings() {
    shell_open(DEFAULT_APPS_URI);
}

fn shell_open(target: &str) {
    let t = HSTRING::from(target);
    unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(t.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            1,
        )
    };
}

fn notify_assoc_changed() {
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
}

// ───────────────────────────── single instance ─────────────────────────────

type CommandHandler = Box<dyn FnMut(LaunchCommand)>;

thread_local! {
    static PENDING: RefCell<VecDeque<LaunchCommand>> = const { RefCell::new(VecDeque::new()) };
    static HANDLER: RefCell<Option<CommandHandler>> = const { RefCell::new(None) };
}

fn dispatch(cmd: LaunchCommand) {
    let handled = HANDLER.with(|h| match h.try_borrow_mut() {
        Ok(mut h) => match h.as_mut() {
            Some(f) => {
                f(cmd.clone());
                true
            }
            None => false,
        },
        Err(_) => false,
    });
    if !handled {
        PENDING.with(|p| {
            let mut p = p.borrow_mut();
            if p.len() < 64 {
                p.push_back(cmd);
            }
        });
    }
}

/// Installs the consumer of launch commands (main thread). Already-queued
/// commands — the first instance's own URL, early forwards — are delivered
/// immediately. The handler runs inside the sink's window procedure: it should
/// enqueue work (e.g. emit an IPC event), not pump messages.
#[allow(dead_code)] // wired by app/bridge: docs/contract-changes.md
pub fn set_command_handler(f: impl FnMut(LaunchCommand) + 'static) {
    HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(f)));
    for c in take_pending_commands() {
        dispatch(c);
    }
}

/// Drains commands received while no handler was installed.
#[allow(dead_code)] // wired by app/bridge: docs/contract-changes.md
pub fn take_pending_commands() -> Vec<LaunchCommand> {
    PENDING.with(|p| p.borrow_mut().drain(..).collect())
}

/// True if this process owns the session-wide instance lock. The handle is
/// intentionally leaked: the mutex lives as long as the process.
fn acquire_instance_lock() -> bool {
    const ERROR_ALREADY_EXISTS: u32 = 183;
    let h = unsafe { CreateMutexW(std::ptr::null(), BOOL(0), MUTEX_NAME) };
    if h.is_invalid() {
        return true; // fail open: better two windows than none
    }
    unsafe { GetLastError() }.0 != ERROR_ALREADY_EXISTS
}

fn forward_to_running_instance(cmds: &[LaunchCommand]) -> bool {
    // An empty payload just brings the running window to the front.
    let payload = encode_commands(cmds);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(sink) =
            unsafe { FindWindowExW(Some(HWND_MESSAGE), None, SINK_CLASS, PCWSTR::null()) }
        {
            // Let the running instance take the foreground.
            unsafe {
                let _ = AllowSetForegroundWindow(u32::MAX); // ASFW_ANY
            }
            let cds = CopyDataStruct {
                dw_data: COPYDATA_MAGIC,
                cb_data: payload.len() as u32,
                lp_data: payload.as_ptr().cast(),
            };
            let mut result = 0usize;
            let r = unsafe {
                SendMessageTimeoutW(
                    sink,
                    WM_COPYDATA,
                    WPARAM(0),
                    LPARAM(&cds as *const _ as isize),
                    SMTO_ABORTIFHUNG,
                    5000,
                    Some(&mut result),
                )
            };
            return r.0 != 0 && result == 1;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

unsafe extern "system" fn sink_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && lp.0 != 0 {
        let cds = unsafe { &*(lp.0 as *const CopyDataStruct) };
        let len = cds.cb_data as usize;
        if cds.dw_data != COPYDATA_MAGIC || len > MAX_COPYDATA || (len > 0 && cds.lp_data.is_null())
        {
            return LRESULT(0);
        }
        let bytes = if len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(cds.lp_data.cast::<u8>(), len) }
        };
        let cmds = decode_commands(bytes);
        bring_main_window_forward();
        for c in cmds {
            dispatch(c);
        }
        return LRESULT(1);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn bring_main_window_forward() {
    unsafe {
        if let Ok(main) = FindWindowW(crate::window::CLASS_NAME, PCWSTR::null()) {
            if IsIconic(main).as_bool() {
                let _ = ShowWindow(main, SW_RESTORE);
            }
            let _ = SetForegroundWindow(main);
        }
    }
}

/// Message-only window that receives forwarded launches. Lives on the main
/// thread (its messages are pumped by the main `GetMessageW` loop).
fn create_sink() -> windows::core::Result<HWND> {
    let wc = WNDCLASSW {
        lpfnWndProc: Some(sink_proc),
        lpszClassName: SINK_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            SINK_CLASS,
            w!("Starlight"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
}

// ───────────────────────────── taskbar ─────────────────────────────

const CLSID_DESTINATION_LIST: GUID = GUID::from_u128(0x77f10cf0_3db5_4966_b520_b7c54fd35ed6);
const CLSID_ENUMERABLE_OBJECT_COLLECTION: GUID =
    GUID::from_u128(0x2d3468c1_36a7_43b6_ac24_d3f02fd9607a);
const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const IID_IOBJECT_ARRAY: GUID = GUID::from_u128(0x92ca9dcd_5622_4bba_a805_5e9f541bd8c9);
const CLSCTX_INPROC_SERVER: u32 = 1;
const COINIT_APARTMENTTHREADED: u32 = 2;

/// Minimal COM declarations (Win32_UI_Shell_Common / PropertiesSystem are not
/// enabled for this crate). Only the vtable slots we call need real
/// signatures; the rest keep the slot order.
#[allow(non_snake_case, dead_code)]
mod com {
    use super::*;

    #[repr(C)]
    pub struct PropertyKey {
        pub fmtid: GUID,
        pub pid: u32,
    }
    pub const PKEY_TITLE: PropertyKey = PropertyKey {
        fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
        pid: 2,
    };

    /// PROPVARIANT holding `VT_LPWSTR` (layout-compatible on x86/x64/ARM64).
    #[repr(C)]
    pub struct PropVariantLpwstr {
        pub vt: u16,
        pub reserved: [u16; 3],
        pub ptr: *const u16,
        pub pad: usize,
    }
    pub const VT_LPWSTR: u16 = 31;

    // Minimal COM declarations (only the vtable slots we call need real signatures;
    // the rest are placeholders kept for the slot order).
    #[windows_core::interface("6332debf-87b5-4670-90c0-5e57b408a49e")]
    pub unsafe trait ICustomDestinationList: windows_core::IUnknown {
        fn SetAppID(&self, id: PCWSTR) -> HRESULT;
        fn BeginList(
            &self,
            min_slots: *mut u32,
            riid: *const GUID,
            removed: *mut *mut c_void,
        ) -> HRESULT;
        fn AppendCategory(&self, category: PCWSTR, items: *mut c_void) -> HRESULT;
        fn AppendKnownCategory(&self, category: i32) -> HRESULT;
        fn AddUserTasks(&self, items: *mut c_void) -> HRESULT;
        fn CommitList(&self) -> HRESULT;
        fn GetRemovedDestinations(&self, riid: *const GUID, out: *mut *mut c_void) -> HRESULT;
        fn DeleteList(&self, id: PCWSTR) -> HRESULT;
        fn AbortList(&self) -> HRESULT;
    }

    #[windows_core::interface("5632b1a4-e38a-400a-928a-d4cd63230295")]
    pub unsafe trait IObjectCollection: windows_core::IUnknown {
        fn GetCount(&self, n: *mut u32) -> HRESULT;
        fn GetAt(&self, i: u32, riid: *const GUID, out: *mut *mut c_void) -> HRESULT;
        fn AddObject(&self, obj: *mut c_void) -> HRESULT;
    }

    #[windows_core::interface("000214f9-0000-0000-c000-000000000046")]
    pub unsafe trait IShellLinkW: windows_core::IUnknown {
        fn GetPath(&self, a: *mut c_void, b: i32, c: *mut c_void, d: u32) -> HRESULT;
        fn GetIDList(&self, a: *mut c_void) -> HRESULT;
        fn SetIDList(&self, a: *const c_void) -> HRESULT;
        fn GetDescription(&self, a: *mut u16, b: i32) -> HRESULT;
        fn SetDescription(&self, s: PCWSTR) -> HRESULT;
        fn GetWorkingDirectory(&self, a: *mut u16, b: i32) -> HRESULT;
        fn SetWorkingDirectory(&self, s: PCWSTR) -> HRESULT;
        fn GetArguments(&self, a: *mut u16, b: i32) -> HRESULT;
        fn SetArguments(&self, s: PCWSTR) -> HRESULT;
        fn GetHotkey(&self, a: *mut u16) -> HRESULT;
        fn SetHotkey(&self, a: u16) -> HRESULT;
        fn GetShowCmd(&self, a: *mut i32) -> HRESULT;
        fn SetShowCmd(&self, a: i32) -> HRESULT;
        fn GetIconLocation(&self, a: *mut u16, b: i32, c: *mut i32) -> HRESULT;
        fn SetIconLocation(&self, path: PCWSTR, index: i32) -> HRESULT;
        fn SetRelativePath(&self, s: PCWSTR, r: u32) -> HRESULT;
        fn Resolve(&self, hwnd: HWND, flags: u32) -> HRESULT;
        fn SetPath(&self, s: PCWSTR) -> HRESULT;
    }

    #[windows_core::interface("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99")]
    pub unsafe trait IPropertyStore: windows_core::IUnknown {
        fn GetCount(&self, n: *mut u32) -> HRESULT;
        fn GetAt(&self, i: u32, key: *mut PropertyKey) -> HRESULT;
        fn GetValue(&self, key: *const PropertyKey, pv: *mut c_void) -> HRESULT;
        fn SetValue(&self, key: *const PropertyKey, pv: *const PropVariantLpwstr) -> HRESULT;
        fn Commit(&self) -> HRESULT;
    }

    fn create<T: Interface>(clsid: &GUID) -> windows::core::Result<T> {
        let mut p = std::ptr::null_mut();
        unsafe {
            CoCreateInstance(
                clsid,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &T::IID,
                &mut p,
            )
            .ok()?;
            Ok(T::from_raw(p))
        }
    }

    pub fn build_jump_list(exe: &Path) -> windows::core::Result<()> {
        let aumid = HSTRING::from(APP_USER_MODEL_ID);
        let exe_w = HSTRING::from(exe.as_os_str());
        unsafe {
            let list: ICustomDestinationList = create(&CLSID_DESTINATION_LIST)?;
            list.SetAppID(PCWSTR(aumid.as_ptr())).ok()?;
            let mut slots = 0u32;
            let mut removed = std::ptr::null_mut();
            list.BeginList(&mut slots, &IID_IOBJECT_ARRAY, &mut removed)
                .ok()?;
            if !removed.is_null() {
                drop(windows_core::IUnknown::from_raw(removed));
            }
            let tasks: IObjectCollection = create(&CLSID_ENUMERABLE_OBJECT_COLLECTION)?;
            for (title, args) in JUMP_TASKS {
                let link: IShellLinkW = create(&CLSID_SHELL_LINK)?;
                let (title_w, args_w) = (HSTRING::from(title), HSTRING::from(args));
                link.SetPath(PCWSTR(exe_w.as_ptr())).ok()?;
                link.SetArguments(PCWSTR(args_w.as_ptr())).ok()?;
                link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0).ok()?;
                link.SetDescription(PCWSTR(title_w.as_ptr())).ok()?;
                let store: IPropertyStore = link.cast()?;
                let pv = PropVariantLpwstr {
                    vt: VT_LPWSTR,
                    reserved: [0; 3],
                    ptr: title_w.as_ptr(),
                    pad: 0,
                };
                store.SetValue(&PKEY_TITLE, &pv).ok()?;
                store.Commit().ok()?;
                tasks.AddObject(link.as_raw()).ok()?;
            }
            // IObjectCollection derives from IObjectArray: same pointer is valid.
            list.AddUserTasks(tasks.as_raw()).ok()?;
            list.CommitList().ok()
        }
    }

    pub fn delete_jump_list() -> windows::core::Result<()> {
        let aumid = HSTRING::from(APP_USER_MODEL_ID);
        unsafe {
            let list: ICustomDestinationList = create(&CLSID_DESTINATION_LIST)?;
            list.DeleteList(PCWSTR(aumid.as_ptr())).ok()
        }
    }
}
use com::*;

/// Jump List tasks shown on the taskbar/Start entry.
pub const JUMP_TASKS: [(&str, &str); 2] = [
    ("Nueva tarjeta", "--new-card"),
    ("Espacio privado", "--private-space"),
];

fn set_app_user_model_id() {
    let id = HSTRING::from(APP_USER_MODEL_ID);
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr())) }.ok() {
        tracing::warn!("AppUserModelID: {e}");
    }
}

fn with_com<R>(f: impl FnOnce() -> R) -> R {
    let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED) };
    let r = f();
    if hr.is_ok() {
        unsafe { CoUninitialize() };
    }
    r
}

// ───────────────────────────── entry points ─────────────────────────────

/// Registers Starlight for the current user (installer: `--register`).
pub fn register_current_user() -> io::Result<()> {
    register(
        &mut HkcuRegistry,
        &this_command_exe()?,
        RegOptions::default(),
    )?;
    notify_assoc_changed();
    Ok(())
}

/// Undoes registration and the Jump List (uninstaller: `--unregister`).
pub fn unregister_current_user() -> io::Result<()> {
    let r = unregister(&mut HkcuRegistry);
    if let Err(e) = with_com(delete_jump_list) {
        tracing::debug!("Jump List: {e}");
    }
    notify_assoc_changed();
    r
}

/// Call once at the very start of `main`, before any window exists. Handles
/// the install/uninstall flags (exits), sets the AppUserModelID, enforces the
/// single instance (a second launch forwards and exits), queues this launch's
/// own commands and refreshes the Jump List in the background.
pub fn startup() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let raw = raw_command_line();
    let cli = parse_cli(&args, raw.as_deref().and_then(single_argument_tail));
    let exit_with = |r: io::Result<()>, what: &str| -> ! {
        match r {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                tracing::error!("{what}: {e}");
                std::process::exit(1)
            }
        }
    };
    let cmds = match cli {
        Cli::Register => exit_with(register_current_user(), "registro"),
        Cli::Unregister => exit_with(unregister_current_user(), "desregistro"),
        Cli::MakeDefault => {
            let r = register_current_user();
            open_default_apps_settings();
            exit_with(r, "registro")
        }
        Cli::Run(cmds) => cmds,
    };

    set_app_user_model_id();

    let multi = std::env::var_os("STARLIGHT_MULTI_INSTANCE").is_some_and(|v| v == "1");
    if !multi && !acquire_instance_lock() {
        if forward_to_running_instance(&cmds) {
            tracing::info!("reenviado a la instancia en marcha");
        } else {
            tracing::warn!("ya hay una instancia de Starlight pero no responde");
        }
        std::process::exit(0);
    }
    if !multi && let Err(e) = create_sink() {
        tracing::warn!("no se pudo crear la ventana de instancia única: {e}");
    }
    for c in cmds {
        dispatch(c);
    }

    if let Ok(exe) = this_command_exe() {
        let _ = std::thread::Builder::new()
            .name("jumplist".into())
            .spawn(move || {
                if let Err(e) = with_com(|| build_jump_list(&exe)) {
                    tracing::warn!("Jump List: {e}");
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// In-memory HKCU: key (case-insensitive) → value name → value.
    #[derive(Default)]
    struct FakeRegistry {
        keys: BTreeMap<String, BTreeMap<String, RegValue>>,
    }

    impl FakeRegistry {
        fn norm(k: &str) -> String {
            k.to_ascii_lowercase()
        }
        fn get(&self, key: &str, name: &str) -> Option<&RegValue> {
            self.keys
                .get(&Self::norm(key))?
                .get(&name.to_ascii_lowercase())
        }
        fn str(&self, key: &str, name: &str) -> &str {
            match self.get(key, name) {
                Some(RegValue::Str(s)) => s,
                other => panic!("{key}\\{name}: {other:?}"),
            }
        }
    }

    impl Registry for FakeRegistry {
        fn set(&mut self, key: &str, name: &str, value: RegValue) -> io::Result<()> {
            assert!(
                !key.starts_with('\\') && !key.to_ascii_uppercase().starts_with("HKEY"),
                "HKCU-relative: {key}"
            );
            self.keys
                .entry(Self::norm(key))
                .or_default()
                .insert(name.to_ascii_lowercase(), value);
            Ok(())
        }
        fn delete_tree(&mut self, key: &str) -> io::Result<()> {
            let k = Self::norm(key);
            let prefix = format!("{k}\\");
            self.keys.retain(|x, _| *x != k && !x.starts_with(&prefix));
            Ok(())
        }
        fn delete_value(&mut self, key: &str, name: &str) -> io::Result<()> {
            if let Some(v) = self.keys.get_mut(&Self::norm(key)) {
                v.remove(&name.to_ascii_lowercase());
            }
            Ok(())
        }
    }

    const EXE: &str = r"C:\Users\u\AppData\Local\Programs\Starlight\Starlight.exe";

    #[test]
    fn registry_layout_is_per_user_and_complete() {
        let mut r = FakeRegistry::default();
        register(&mut r, Path::new(EXE), RegOptions::default()).unwrap();

        // Everything lives under Software\ (HKCU-relative): no machine keys.
        assert!(r.keys.keys().all(|k| k.starts_with("software\\")));

        let cap = r
            .str(r"Software\RegisteredApplications", "Starlight")
            .to_owned();
        assert_eq!(cap, CAPABILITIES_KEY);
        assert_eq!(r.str(&cap, "ApplicationName"), "Starlight");
        assert_eq!(
            r.str(&format!(r"{cap}\StartMenu"), "StartMenuInternet"),
            "Starlight"
        );
        for scheme in ["http", "https"] {
            assert_eq!(r.str(&format!(r"{cap}\URLAssociations"), scheme), PROG_ID);
        }
        assert!(
            r.get(&format!(r"{cap}\URLAssociations"), "mailto")
                .is_none()
        );
        for ext in [".htm", ".html"] {
            assert_eq!(r.str(&format!(r"{cap}\FileAssociations"), ext), PROG_ID);
            assert!(
                r.get(&format!(r"Software\Classes\{ext}\OpenWithProgids"), PROG_ID)
                    .is_some()
            );
        }
        // The ProgID opens the launcher with the injection-safe single argument.
        let cmd = r.str(r"Software\Classes\StarlightHTML\shell\open\command", "");
        assert_eq!(cmd, format!("\"{EXE}\" --single-argument %1"));
        assert_eq!(
            r.str(r"Software\Classes\StarlightHTML\DefaultIcon", ""),
            format!("\"{EXE}\",0")
        );
        assert_eq!(
            r.str(
                r"Software\Classes\StarlightHTML\Application",
                "AppUserModelID"
            ),
            APP_USER_MODEL_ID
        );
        assert_eq!(
            r.str(&format!(r"{CLIENT_KEY}\shell\open\command"), ""),
            format!("\"{EXE}\"")
        );
        assert_eq!(
            r.get(&format!(r"{CLIENT_KEY}\InstallInfo"), "IconsVisible"),
            Some(&RegValue::Dword(1))
        );
    }

    #[test]
    fn mailto_is_opt_in() {
        let mut r = FakeRegistry::default();
        register(&mut r, Path::new(EXE), RegOptions { mailto: true }).unwrap();
        assert_eq!(
            r.str(&format!(r"{CAPABILITIES_KEY}\URLAssociations"), "mailto"),
            PROG_ID
        );
    }

    #[test]
    fn unregister_removes_only_starlight() {
        let mut r = FakeRegistry::default();
        r.set(
            r"Software\RegisteredApplications",
            "Edge",
            RegValue::Str("x".into()),
        )
        .unwrap();
        r.set(
            r"Software\Classes\.html\OpenWithProgids",
            "MSEdgeHTM",
            RegValue::Str("".into()),
        )
        .unwrap();
        r.set(
            r"Software\Clients\StartMenuInternet\Firefox",
            "",
            RegValue::Str("Firefox".into()),
        )
        .unwrap();
        r.set(
            r"Software\Classes\StarlightHTMLOther",
            "",
            RegValue::Str("keep".into()),
        )
        .unwrap();
        register(&mut r, Path::new(EXE), RegOptions { mailto: true }).unwrap();
        unregister(&mut r).unwrap();

        assert!(
            r.get(r"Software\RegisteredApplications", "Starlight")
                .is_none()
        );
        assert!(r.get(r"Software\RegisteredApplications", "Edge").is_some());
        assert!(
            r.get(r"Software\Classes\.html\OpenWithProgids", PROG_ID)
                .is_none()
        );
        assert!(
            r.get(r"Software\Classes\.html\OpenWithProgids", "MSEdgeHTM")
                .is_some()
        );
        assert!(
            r.get(r"Software\Clients\StartMenuInternet\Firefox", "")
                .is_some()
        );
        assert!(
            r.get(r"Software\Classes\StarlightHTMLOther", "").is_some(),
            "prefix-only match must survive"
        );
        let left: Vec<_> = r
            .keys
            .keys()
            .filter(|k| k.contains("starlight\\") || k.ends_with("starlighthtml"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        // Idempotent.
        unregister(&mut r).unwrap();
    }

    #[test]
    fn url_validation() {
        assert_eq!(
            validate_url("https://example.com/a?b#c").as_deref(),
            Some("https://example.com/a?b#c")
        );
        assert_eq!(
            validate_url("\"HTTP://Example.com\"").as_deref(),
            Some("http://Example.com")
        );
        for bad in [
            "",
            "file:///C:/x",
            "javascript:alert(1)",
            "mailto:a@b.c",
            "starlight://app/x",
            "https://",
            "https:///path",
            "https://user@evil.com/",
            "https://a b.com",
            "https://a.com/\u{0}",
            "--register",
            "ms-settings:defaultapps",
        ] {
            assert_eq!(validate_url(bad), None, "{bad:?}");
        }
        assert!(validate_url(&format!("https://a.com/{}", "x".repeat(MAX_URL))).is_none());
    }

    #[test]
    fn cli_parsing() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parse_cli(&a(&["--register"]), None), Cli::Register);
        assert_eq!(parse_cli(&a(&["--unregister"]), None), Cli::Unregister);
        assert_eq!(parse_cli(&a(&["--make-default"]), None), Cli::MakeDefault);
        assert_eq!(
            parse_cli(
                &a(&[
                    "https://a.com",
                    "file:///x",
                    "--new-card",
                    "--private-space"
                ]),
                None
            ),
            Cli::Run(vec![
                LaunchCommand::OpenUrl("https://a.com".into()),
                LaunchCommand::NewCard,
                LaunchCommand::PrivateSpace
            ])
        );
        // --single-argument: the raw tail is one URL, even if it looks like flags.
        let raw = r#""C:\x\Starlight.exe" --single-argument https://a.com/?q=--unregister x"#;
        let tail = single_argument_tail(raw);
        assert_eq!(tail, Some("https://a.com/?q=--unregister x"));
        assert_eq!(
            parse_cli(
                &a(&["--single-argument", "https://a.com/?q=--unregister", "x"]),
                tail
            ),
            Cli::Run(vec![])
        );
        let raw = r#""C:\x\Starlight.exe" --single-argument https://a.com/?q=--unregister"#;
        assert_eq!(
            parse_cli(
                &a(&["--single-argument", "https://a.com/?q=--unregister"]),
                single_argument_tail(raw)
            ),
            Cli::Run(vec![LaunchCommand::OpenUrl(
                "https://a.com/?q=--unregister".into()
            )])
        );
        let many: Vec<String> = (0..40).map(|i| format!("https://a{i}.com")).collect();
        assert!(matches!(parse_cli(&many, None), Cli::Run(v) if v.len() == MAX_COMMANDS));
    }

    #[test]
    fn copydata_roundtrip_and_validation() {
        let cmds = vec![
            LaunchCommand::OpenUrl("https://a.com/x".into()),
            LaunchCommand::NewCard,
            LaunchCommand::PrivateSpace,
        ];
        assert_eq!(decode_commands(&encode_commands(&cmds)), cmds);
        assert_eq!(
            decode_commands(b"open file:///C:/secret\nopen javascript:x\nunknown\n"),
            vec![]
        );
        assert_eq!(decode_commands(&[0xff, 0xfe]), vec![]);
        assert_eq!(decode_commands(&vec![b'a'; MAX_COPYDATA + 1]), vec![]);
    }

    #[test]
    fn command_exe_prefers_launcher() {
        let app = Path::new(r"C:\P\Starlight\app-0.2.0\starlight.exe");
        assert_eq!(
            command_exe(app, |_| true),
            Path::new(r"C:\P\Starlight\Starlight.exe")
        );
        assert_eq!(command_exe(app, |_| false), app);
        let dev = Path::new(r"C:\src\target\release\starlight.exe");
        assert_eq!(command_exe(dev, |_| true), dev);
    }

    #[test]
    fn pending_queue_and_handler() {
        let _ = take_pending_commands();
        dispatch(LaunchCommand::NewCard);
        let got = std::rc::Rc::new(RefCell::new(vec![]));
        let g = got.clone();
        set_command_handler(move |c| g.borrow_mut().push(c));
        dispatch(LaunchCommand::PrivateSpace);
        assert_eq!(
            *got.borrow(),
            vec![LaunchCommand::NewCard, LaunchCommand::PrivateSpace]
        );
        assert!(take_pending_commands().is_empty());
    }
}
