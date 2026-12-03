//! Native file / folder picker (`IFileOpenDialog`) for Settings → Widgets. Runs on its own
//! STA thread (never inside the app's borrowed message handler) with the main window as
//! owner, so the dialog is modal to Starlight.

use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, w};

/// Shows the dialog and returns the chosen path (`None` if cancelled or on error).
pub fn pick(owner: isize, folder: bool) -> Option<PathBuf> {
    pick_with(owner, folder, None)
}

/// Like [`pick`] with a custom dialog title (e.g. loading an unpacked extension folder).
pub fn pick_titled(owner: isize, folder: bool, title: &str) -> Option<PathBuf> {
    pick_with(owner, folder, Some(title))
}

fn pick_with(owner: isize, folder: bool, title: Option<&str>) -> Option<PathBuf> {
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return None;
        }
        let r = (|| -> windows::core::Result<Option<PathBuf>> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let mut opts = d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
            if folder {
                opts |= FOS_PICKFOLDERS;
                d.SetTitle(&HSTRING::from("Instalar widget desde una carpeta (modo desarrollador)"))?;
            } else {
                opts |= FOS_FILEMUSTEXIST;
                d.SetTitle(&HSTRING::from("Instalar widget (.slw firmado)"))?;
                let filters = [COMDLG_FILTERSPEC { pszName: w!("Widget de Starlight (*.slw)"), pszSpec: w!("*.slw") }];
                d.SetFileTypes(&filters)?;
            }
            if let Some(t) = title {
                d.SetTitle(&HSTRING::from(t))?;
            }
            d.SetOptions(opts)?;
            if d.Show(Some(HWND(owner as *mut _))).is_err() {
                return Ok(None); // cancelled
            }
            let item = d.GetResult()?;
            let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            Ok(s.map(PathBuf::from))
        })();
        CoUninitialize();
        r.unwrap_or_else(|e| {
            tracing::warn!("selector de archivos: {e}");
            None
        })
    }
}
