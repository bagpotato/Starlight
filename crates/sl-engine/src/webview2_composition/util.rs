//! Small helpers around WebView2 out-parameters.

use webview2_com::take_pwstr;
use windows::core::{BOOL, PWSTR};

/// Calls a COM getter with a `*mut PWSTR` out-param and returns an owned String
/// (the CoTaskMem buffer is freed).
pub fn get_string(f: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> windows::core::Result<String> {
    let mut p = PWSTR::null();
    f(&mut p)?;
    Ok(take_pwstr(p))
}

pub fn get_bool(f: impl FnOnce(*mut BOOL) -> windows::core::Result<()>) -> windows::core::Result<bool> {
    let mut b = BOOL::default();
    f(&mut b)?;
    Ok(b.as_bool())
}

pub fn get<T: Default>(f: impl FnOnce(*mut T) -> windows::core::Result<()>) -> windows::core::Result<T> {
    let mut v = T::default();
    f(&mut v)?;
    Ok(v)
}

pub use crate::policy::origin_of;
