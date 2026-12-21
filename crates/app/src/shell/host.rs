//! Native desktop `Host` implementation used by the HTTP shell (`rfd` dialogs + SSE events).

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Arc,
};

use app::backend::Host;
use serde_json::value::RawValue;
use tokio::sync::Notify;

use super::{events::EventHub, open_with_os};

pub struct HttpHost {
    pub events: Arc<EventHub>,
    pub shutdown: Arc<Notify>,
}

impl Host for HttpHost {
    fn emit(&self, event: &str, payload: Box<RawValue>) {
        self.events.emit(event, payload.get().to_owned());
    }

    fn pick_file(
        &self,
        title: &str,
        filter: &str,
        extensions: &[&str],
        start: Option<&Path>,
    ) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new()
            .set_title(title)
            .add_filter(filter, extensions);
        if let Some(dir) = start
            && dir.is_dir()
        {
            dialog = dialog.set_directory(dir);
        }
        dialog.pick_file()
    }

    fn pick_files(&self, title: &str, filter: &str, extensions: &[&str]) -> Vec<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if !extensions.is_empty() {
            dialog = dialog.add_filter(filter, extensions);
        }
        dialog.pick_files().unwrap_or_default()
    }

    fn save_file(&self, title: &str, default_name: &str, extensions: &[&str]) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(default_name);
        if !extensions.is_empty() {
            dialog = dialog.add_filter(title, extensions);
        }
        dialog.save_file()
    }

    fn open_path(&self, path: &Path) {
        open_with_os(path.as_os_str());
    }

    fn open_url(&self, url: &str) {
        open_with_os(OsStr::new(url));
    }

    fn quit(&self) {
        self.shutdown.notify_waiters();
    }
}
