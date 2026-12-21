//! Tauri desktop window shell: exposes only `call` and raw-byte `kit_upload`.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Arc,
};

use app::backend::{Backend, Host, Options, Reply};
use serde_json::{Value, json, value::RawValue};
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, State, WindowEvent,
    ipc::{InvokeBody, Request},
};
use tauri_plugin_dialog::DialogExt;

use super::{gtakit_arg, open_with_os, window};

type Shared<'a> = State<'a, Arc<Backend>>;

#[tauri::command(async)]
fn call(b: Shared<'_>, name: String, body: Option<Value>) -> Reply {
    let body = body.unwrap_or_else(|| json!({}));
    b.dispatch(&name, &body)
}

#[tauri::command(async)]
fn kit_upload(b: Shared<'_>, request: Request<'_>) -> Reply {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("上传的 kit 文件格式不对".into());
    };
    b.kit_upload(bytes)
}

struct TauriHost(AppHandle);

impl Host for TauriHost {
    fn emit(&self, event: &str, payload: Box<RawValue>) {
        let _ = self.0.emit(event, payload);
    }
    fn pick_file(
        &self,
        title: &str,
        filter: &str,
        extensions: &[&str],
        start: Option<&Path>,
    ) -> Option<PathBuf> {
        let mut dialog = self
            .0
            .dialog()
            .file()
            .set_title(title)
            .add_filter(filter, extensions);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        dialog.blocking_pick_file()?.into_path().ok()
    }
    fn pick_files(&self, title: &str, filter: &str, extensions: &[&str]) -> Vec<PathBuf> {
        let mut dialog = self.0.dialog().file().set_title(title);
        if !extensions.is_empty() {
            dialog = dialog.add_filter(filter, extensions);
        }
        dialog
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| p.into_path().ok())
            .collect()
    }
    fn save_file(&self, title: &str, default_name: &str, extensions: &[&str]) -> Option<PathBuf> {
        let mut dialog = self
            .0
            .dialog()
            .file()
            .set_title(title)
            .set_file_name(default_name);
        if !extensions.is_empty() {
            dialog = dialog.add_filter(title, extensions);
        }
        dialog.blocking_save_file()?.into_path().ok()
    }
    fn open_path(&self, path: &Path) {
        open_with_os(path.as_os_str());
    }
    fn open_url(&self, url: &str) {
        open_with_os(OsStr::new(url));
    }
    fn quit(&self) {
        self.0.exit(0);
    }
}

/// A second launch focuses the running window and hands over its `.gtakit`.
fn second_instance(app: &AppHandle, argv: Vec<String>, _cwd: String) {
    if let Some(window) = app.get_webview_window(window::MAIN) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    if let Some(file) = gtakit_arg(&argv) {
        let _ = app.emit("open-kit", file);
    }
}

pub fn run(options: Options) {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(second_instance))
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let host = Arc::new(TauriHost(app.handle().clone()));
            app.manage(Backend::new(options, host));
            app.manage(window::Reopening::default());
            window::open(app.handle())?;
            window::watch(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Arc<Backend>>().busy()
            {
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![call, kit_upload])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|handle, event| match event {
            RunEvent::ExitRequested {
                code: None, api, ..
            } if handle.state::<window::Reopening>().active() => api.prevent_exit(),
            RunEvent::Exit => handle.state::<Arc<Backend>>().remove_uploads(),
            _ => {}
        }),
        Err(error) => eprintln!("{error}"),
    }
}
