//! `.gtakit` packages waiting for confirmation (`E`, `H`, `Ht` and the kit routes in Node).

use engine::kit::LocalizedText;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use install::{ImportProgress, InstallProgress, PatchImportRequest};
use serde_json::{Value, json};

use super::{Backend, Reply, empty, jobs::now_ms, raw};

/// A package the user opened but has not imported yet.
pub struct Pending {
    pub file: PathBuf,
    /// Uploaded copies live in `kits/` and are removed when discarded.
    pub temp: bool,
    pub info: Value,
}

impl Backend {
    /// Reads the package and makes it the pending one; uploads are deleted again if unreadable.
    pub(super) fn set_pending(&self, file: &Path, temp: bool) -> Reply {
        let info = match self.package_info(file) {
            Ok(info) => info,
            Err(error) => {
                if temp {
                    let _ = fs::remove_file(file);
                    self.lock().uploads.retain(|f| f != file);
                }
                return Err(error);
            }
        };
        self.discard_pending();
        self.lock().pending = Some(Pending {
            file: file.to_path_buf(),
            temp,
            info: info.clone(),
        });
        self.emit("pending", &info);
        raw(&info)
    }

    fn package_info(&self, file: &Path) -> Result<Value, String> {
        let preview = install::inspect_gtakit(file, Some(&self.kits_dir()), self.locale())
            .map_err(|e| e.to_string())?;
        let kit = &preview.kit;
        let locale = self.locale();
        Ok(json!({
            "id": kit.id,
            "name": kit.resolve_name(locale),
            "desc": (kit.desc != LocalizedText::Missing).then(|| kit.resolve_desc(locale)),
            "version": kit.version,
            "minInstaller": kit.min_installer,
            "group": kit.group,
            "external": kit.external,
            "exclusive": kit.exclusive,
            "required": kit.required,
            "patch": kit.patch,
            "autoInstall": kit.auto_install,
            "files": preview.entry_count,
            "size": preview.total_bytes,
            "problem": kit.problem,
            "current": preview.current_version,
            "file": file.file_name().map(|n| n.to_string_lossy().into_owned()),
        }))
    }

    fn discard_pending(&self) {
        let mut inner = self.lock();
        if let Some(old) = inner.pending.take()
            && old.temp
        {
            let _ = fs::remove_file(&old.file);
            inner.uploads.retain(|f| *f != old.file);
        }
    }

    /// Raw bytes from the window's file drop; the name is not used, like in Node.
    pub fn kit_upload(&self, bytes: &[u8]) -> Reply {
        let kits = self.kits_dir();
        fs::create_dir_all(&kits).map_err(|e| e.to_string())?;
        let random = (now_ms() ^ u64::from(std::process::id()).rotate_left(29)) & 0xffff_ffff_ffff;
        let file = kits.join(format!(".upload-{random:012x}.gtakit"));
        self.lock().uploads.push(file.clone());
        if let Err(error) = fs::write(&file, bytes) {
            let _ = fs::remove_file(&file);
            self.lock().uploads.retain(|f| *f != file);
            return Err(error.to_string());
        }
        self.set_pending(&file, true)
    }

    pub fn kit_pick(&self) -> Reply {
        match self.host.pick_file(
            "选择 .gtakit 文件",
            "GTA5 字体包 kit (*.gtakit)",
            &["gtakit"],
            None,
        ) {
            Some(file) => self.set_pending(&file, false),
            None => raw(&json!({ "cancelled": true })),
        }
    }

    pub fn kit_open(&self, body: &Value) -> Reply {
        let path = body.get("path").and_then(Value::as_str).unwrap_or_default();
        self.set_pending(Path::new(path), false)
    }

    pub fn kit_discard(&self) -> Reply {
        self.discard_pending();
        empty()
    }

    pub fn kit_import(self: &Arc<Self>) -> Reply {
        let (file, info) = {
            let inner = self.lock();
            let pending = inner.pending.as_ref().ok_or("没有待导入的 kit")?;
            (pending.file.clone(), pending.info.clone())
        };
        let flag = |name| info.get(name).and_then(Value::as_bool).unwrap_or(false);
        if flag("required") && !flag("patch") {
            return Err("基础包只能随安装器更新".into());
        }
        let text = |name| {
            info.get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let (id, name, label) = (text("id"), text("name"), text("file"));
        if flag("patch") {
            return self.import_patch(file, id, name, label);
        }
        let backend = Arc::clone(self);
        let kits_dir = self.kits_dir();
        let locale = self.locale();
        let group = info.get("group").cloned().unwrap_or(Value::Null);
        self.start_job("import", format!("导入「{name}」"), move |job| {
            job.step(&format!("解压并校验 {label}"), |job| {
                let on_import = |p: ImportProgress| job.progress(p.done_bytes, p.total_bytes);
                install::import_gtakit(&file, &kits_dir, locale, Some(&on_import))
                    .map_err(|e| e.to_string())
            })?;
            backend.lock().sizes.remove(&id);
            backend.finish_import(&file);
            Ok(json!({ "id": id, "name": name, "group": group }))
        })
    }

    /// A `patch` package is applied to the current installation instead of being kept.
    fn import_patch(
        self: &Arc<Self>,
        file: PathBuf,
        id: String,
        name: String,
        label: String,
    ) -> Reply {
        let game_dir = self.lock().game_dir.clone().unwrap_or_default();
        let request = PatchImportRequest {
            home_dir: self.home().to_path_buf(),
            game_dir,
            gtakit_path: file.clone(),
            locale: self.locale(),
            vanilla_dir: self.options.vanilla_dir.clone(),
            key_container: self.options.key_container.clone(),
            skip_process_check: false,
        };
        let backend = Arc::clone(self);
        self.start_job("import", format!("应用补丁「{name}」"), move |job| {
            job.begin_step(&format!("解压补丁 {label}"));
            let on_import = |p: ImportProgress| job.progress(p.done_bytes, p.total_bytes);
            let on_install = |p: InstallProgress| {
                if p.stage == "backup" {
                    job.begin_step("写入游戏文件");
                }
                job.log(p.message);
            };
            let outcome =
                install::apply_gtakit_patch(&request, Some(&on_import), Some(&on_install));
            job.finish_step(outcome.is_ok());
            let outcome = outcome.map_err(|e| e.to_string())?;
            job.warnings(&outcome.install.warnings);
            backend.finish_import(&file);
            Ok(json!({ "id": id, "name": name, "patch": true }))
        })
    }

    /// Clears the pending package if it is still the one that was imported.
    fn finish_import(&self, file: &Path) {
        // Imported kits may replace donor fonts the custom-font resolver has cached.
        self.lock().font = None;
        let current = self.lock().pending.as_ref().map(|p| p.file.clone());
        if current.as_deref() == Some(file) {
            self.discard_pending();
        }
    }

    /// Deletes uploads that were never imported; called when the window closes.
    pub fn remove_uploads(&self) {
        let uploads = std::mem::take(&mut self.lock().uploads);
        for file in uploads {
            let _ = fs::remove_file(file);
        }
    }
}
