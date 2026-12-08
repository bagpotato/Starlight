//! Native file / folder picker (GTK `FileDialog`, through the desktop portal when
//! available) for Settings → Widgets and unpacked extensions. Called from a worker
//! thread: the dialog runs on the UI thread and the worker blocks until it closes.

use std::path::PathBuf;

use gtk::prelude::*;
use gtk::{gio, glib};

use super::PickerOwner;

/// Shows the dialog and returns the chosen path (`None` if cancelled or on error).
pub fn pick(owner: PickerOwner, folder: bool) -> Option<PathBuf> {
    let title = if folder { "Instalar widget desde una carpeta" } else { "Instalar paquete de widget (.slw)" };
    pick_titled(owner, folder, title)
}

/// Like [`pick`] with a custom dialog title.
pub fn pick_titled(_owner: PickerOwner, folder: bool, title: &str) -> Option<PathBuf> {
    let (tx, rx) = std::sync::mpsc::channel::<Option<PathBuf>>();
    let title = title.to_owned();
    glib::MainContext::default().invoke(move || {
        let dialog = gtk::FileDialog::builder().title(title).modal(true).build();
        if !folder {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Paquete de widget (*.slw)"));
            filter.add_pattern("*.slw");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));
        }
        let parent = super::window::main_window();
        let done = move |r: Result<gio::File, glib::Error>| {
            let _ = tx.send(r.ok().and_then(|f| f.path()));
        };
        if folder {
            dialog.select_folder(parent.as_ref(), None::<&gio::Cancellable>, done);
        } else {
            dialog.open(parent.as_ref(), None::<&gio::Cancellable>, done);
        }
    });
    rx.recv().ok().flatten()
}
