//! Per-user data folders, per operating system. Never the (shared, world-writable)
//! temp directory.
//!
//! | OS      | [`app_data_dir`]                                   |
//! |---------|----------------------------------------------------|
//! | Windows | `%LOCALAPPDATA%\Starlight`                         |
//! | Linux   | `$XDG_DATA_HOME/starlight` (`~/.local/share/...`)  |

use std::path::PathBuf;

/// Starlight's per-user data folder (database, widgets, web profiles...).
pub fn app_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        local_app_data().map(|b| b.join("Starlight"))
    }
    #[cfg(not(windows))]
    {
        xdg_data_home().map(|b| b.join("starlight"))
    }
}

/// The user's local application data folder: `%LOCALAPPDATA%` if it is an
/// absolute path, else the `FOLDERID_LocalAppData` known folder.
#[cfg(windows)]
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

/// `$XDG_DATA_HOME` if absolute (the spec says relative values are invalid),
/// else `$HOME/.local/share`.
#[cfg(not(windows))]
pub fn xdg_data_home() -> Option<PathBuf> {
    resolve_xdg(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"), ".local/share")
}

/// `$XDG_CACHE_HOME` if absolute, else `$HOME/.cache`.
#[cfg(not(windows))]
pub fn xdg_cache_home() -> Option<PathBuf> {
    resolve_xdg(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME"), ".cache")
}

#[cfg(not(windows))]
fn resolve_xdg(var: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>, fallback: &str) -> Option<PathBuf> {
    if let Some(p) = var.map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Some(p);
    }
    home.map(PathBuf::from).filter(|p| p.is_absolute()).map(|h| h.join(fallback))
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn xdg_rules() {
        let r = |v: Option<&str>, h: Option<&str>| resolve_xdg(v.map(Into::into), h.map(Into::into), ".local/share");
        assert_eq!(r(Some("/data"), Some("/home/u")), Some(PathBuf::from("/data")));
        // Relative XDG values are ignored.
        assert_eq!(r(Some("rel"), Some("/home/u")), Some(PathBuf::from("/home/u/.local/share")));
        assert_eq!(r(None, Some("/home/u")), Some(PathBuf::from("/home/u/.local/share")));
        assert_eq!(r(None, Some("rel")), None);
        assert_eq!(r(None, None), None);
    }
}
