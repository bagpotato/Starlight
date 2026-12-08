//! WebView2 Evergreen runtime detection. Starlight never ships or updates the
//! runtime: Windows (Edge Update) keeps it current. We only check it is there
//! and, if not, point the user at Microsoft's Evergreen bootstrapper.

/// Microsoft's Evergreen bootstrapper (small online installer).
pub const BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Edge Update client GUID of the WebView2 Evergreen runtime.
#[cfg(windows)]
const CLIENT_KEY: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

/// Installed runtime version (`pv`), or `None` if missing. Checks per-machine
/// (WOW6432Node and native) and per-user installs, as Microsoft documents.
#[cfg(windows)]
pub fn runtime_version() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let probes: [(HKEY, String); 3] = [
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\{CLIENT_KEY}"),
        ),
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\{CLIENT_KEY}")),
        (HKEY_CURRENT_USER, format!(r"Software\{CLIENT_KEY}")),
    ];
    probes
        .iter()
        .find_map(|(root, key)| read_string(*root, key, "pv").filter(|v| is_installed_version(v)))
}

#[cfg(not(windows))]
pub fn runtime_version() -> Option<String> {
    None
}

/// `pv` exists but is empty or `0.0.0.0` after an uninstall.
pub fn is_installed_version(pv: &str) -> bool {
    let pv = pv.trim();
    !pv.is_empty() && pv != "0.0.0.0"
}

#[cfg(windows)]
fn read_string(
    root: windows::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
) -> Option<String> {
    use windows::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    let mut buf = [0u16; 128];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            root,
            &k,
            &v,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if ok.is_err() {
        return None;
    }
    let n = (len as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..n]);
    Some(s.trim_end_matches('\0').to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_semantics() {
        assert!(super::is_installed_version("131.0.2903.70"));
        assert!(!super::is_installed_version("0.0.0.0"));
        assert!(!super::is_installed_version(" "));
    }
}
