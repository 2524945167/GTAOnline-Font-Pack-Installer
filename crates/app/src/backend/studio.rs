use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use install::{
    ImportProgress, InstallProgress, InstallRequest,
    studio::{self, Studio},
};
use serde_json::{Value, json};

use super::{Backend, Reply, empty, raw, str_field};

impl Backend {
    pub fn op_catalog(&self, _body: &Value) -> Reply {
        raw(&features::op_catalog())
    }

    pub fn studio_list(&self, _body: &Value) -> Reply {
        raw(&Studio::new(self.home())
            .list(self.locale())
            .map_err(message)?)
    }

    pub fn studio_create(&self, body: &Value) -> Reply {
        let id = required(body, "id")?;
        let kit = Studio::new(self.home())
            .create(id, required(body, "name")?)
            .map_err(message)?;
        self.studio_changed(id);
        raw(&kit)
    }

    pub fn studio_get(&self, body: &Value) -> Reply {
        raw(&Studio::new(self.home())
            .get(required(body, "id")?)
            .map_err(message)?)
    }

    pub fn studio_save(&self, body: &Value) -> Reply {
        let id = required(body, "id")?;
        let kit = body.get("kit").ok_or("缺少 kit")?;
        let problems = Studio::new(self.home())
            .save(id, kit, self.locale())
            .map_err(message)?;
        self.studio_changed(id);
        raw(&json!({ "problems": problems }))
    }

    pub fn studio_delete(&self, body: &Value) -> Reply {
        let id = required(body, "id")?;
        Studio::new(self.home()).delete(id).map_err(message)?;
        self.studio_changed(id);
        empty()
    }

    pub fn studio_add_files(&self, body: &Value) -> Reply {
        let id = required(body, "id")?;
        let studio = Studio::new(self.home());
        studio.dir(id).map_err(message)?;
        let chosen = self.host.pick_files("添加组件文件", "所有文件", &[]);
        let added = studio
            .add_files(id, str_field(body, "dir"), &chosen)
            .map_err(message)?;
        if !added.is_empty() {
            self.studio_changed(id);
        }
        raw(&json!({ "added": added }))
    }

    pub fn studio_remove_file(&self, body: &Value) -> Reply {
        let id = required(body, "id")?;
        Studio::new(self.home())
            .remove_file(id, required(body, "path")?)
            .map_err(message)?;
        self.studio_changed(id);
        empty()
    }

    pub fn game_search(&self, body: &Value) -> Reply {
        let query = str_field(body, "query").ok_or("缺少 query")?;
        let limit = body.get("limit").and_then(Value::as_u64).unwrap_or(100);
        raw(&studio::game_search(
            self.home(),
            &self.studio_game()?,
            &self.keys()?,
            query,
            limit as usize,
        )
        .map_err(message)?)
    }

    pub fn game_read(&self, body: &Value) -> Reply {
        let path = required(body, "path")?;
        let max = body
            .get("maxBytes")
            .and_then(Value::as_u64)
            .unwrap_or(256 * 1024);
        raw(&studio::game_read(&self.studio_game()?, &self.keys()?, path, max).map_err(message)?)
    }

    pub fn studio_extract(&self, body: &Value) -> Reply {
        let id = required(body, "id")?;
        let added = Studio::new(self.home())
            .extract(
                id,
                &self.studio_game()?,
                &self.keys()?,
                required(body, "path")?,
                str_field(body, "to"),
            )
            .map_err(message)?;
        self.studio_changed(id);
        raw(&json!({ "added": added }))
    }

    pub fn studio_test(&self, body: &Value) -> Reply {
        raw(&studio::test(
            self.home(),
            &self.studio_game()?,
            required(body, "id")?,
            &kit_ids(body)?,
            parameters(body)?,
            self.options.key_container.as_deref(),
            self.locale(),
        ))
    }

    pub fn studio_export(&self, body: &Value) -> Reply {
        let id = required(body, "id")?;
        let studio = Studio::new(self.home());
        let dir = studio.dir(id).map_err(message)?;
        let Some(path) = self
            .host
            .save_file("导出工坊组件", &format!("{id}.gtakit"), &["gtakit"])
        else {
            return raw(&json!({ "path": null }));
        };
        let auto = body
            .get("autoInstall")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        studio::pack_to(&dir, &path, Some(auto)).map_err(message)?;
        raw(&json!({ "path": path }))
    }

    pub fn kit_import_install(&self, body: &Value) -> Reply {
        let game_dir = self.studio_game()?;
        self.keys()?;
        let (file, id, name, patch) = {
            let locked = self.lock();
            let pending = locked.pending.as_ref().ok_or("没有待导入的 kit")?;
            let patch = pending
                .info
                .get("patch")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if pending.info.get("required").and_then(Value::as_bool) == Some(true) && !patch {
                return Err("基础包只能随安装器更新".into());
            }
            (
                pending.file.clone(),
                required(&pending.info, "id")?.to_owned(),
                required(&pending.info, "name")?.to_owned(),
                patch,
            )
        };
        let mut selected = kit_ids(body)?;
        if !selected.contains(&id) {
            selected.push(id.clone());
        }
        let backend = self.me.upgrade().ok_or("安装器已关闭")?;
        if patch {
            return backend.kit_import();
        }
        let request = InstallRequest {
            home_dir: self.home().to_owned(),
            game_dir,
            kit_ids: selected,
            extra_kits: Vec::new(),
            params: parameters(body)?,
            locale: self.locale(),
            vanilla_dir: self.options.vanilla_dir.clone(),
            key_container: self.options.key_container.clone(),
            product_version: Some(update::DEFAULT_VERSION.to_owned()),
            skip_process_check: false,
            verify_game_files: install::load_settings(self.home()).1,
            crash_point: None,
        };
        let task_backend = backend.clone();
        backend.start_job(
            "install",
            format!("导入并安装「{name}」"),
            move |job| task_backend.run_import_install(job, &file, &id, &request),
        )
    }

    fn run_import_install(
        &self,
        job: &super::jobs::JobContext,
        file: &Path,
        id: &str,
        request: &InstallRequest,
    ) -> Result<Value, String> {
        if self.process.is_game_running_fresh() {
            return Err("游戏正在运行，请先关闭游戏和 Rockstar 启动器".into());
        }
        job.step("导入组件", |job| {
            let progress = |p: ImportProgress| job.progress(p.done_bytes, p.total_bytes);
            install::import_gtakit(file, &self.kits_dir(), request.locale, Some(&progress))
                .map_err(message)
        })?;
        self.complete_studio_import(id, file);
        job.begin_step("安装组件");
        let progress = |p: InstallProgress| {
            if p.stage == "commit" {
                job.begin_step("写入游戏目录");
            }
            job.log(p.message);
        };
        let result = install::install(request, Some(&progress));
        job.finish_step(result.is_ok());
        let outcome = result.map_err(message)?;
        job.warnings(&outcome.warnings);
        Ok(if outcome.unchanged {
            json!({ "unchanged": true })
        } else {
            Value::Null
        })
    }

    fn studio_game(&self) -> Result<PathBuf, String> {
        self.lock()
            .game_dir
            .clone()
            .ok_or_else(|| "请先选择游戏目录".into())
    }

    fn studio_changed(&self, id: &str) {
        let mut state = self.lock();
        state.sizes.remove(id);
        state.font = None;
        drop(state);
        self.push_state();
    }

    fn complete_studio_import(&self, id: &str, file: &Path) {
        let mut state = self.lock();
        state.sizes.remove(id);
        state.font = None;
        if state
            .pending
            .as_ref()
            .is_some_and(|pending| pending.file.as_path() == file)
        {
            if state.pending.take().is_some_and(|pending| pending.temp) {
                let _ = fs::remove_file(file);
                state.uploads.retain(|path| path != file);
            }
            drop(state);
            self.emit("pending", &Value::Null);
        }
    }
}

fn required<'a>(body: &'a Value, key: &str) -> Result<&'a str, String> {
    str_field(body, key)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("缺少 {key}"))
}

fn kit_ids(body: &Value) -> Result<Vec<String>, String> {
    body.get("kits").map_or_else(
        || Ok(Vec::new()),
        |value| serde_json::from_value(value.clone()).map_err(message),
    )
}

fn parameters(body: &Value) -> Result<BTreeMap<String, Value>, String> {
    body.get("params").map_or_else(
        || Ok(BTreeMap::new()),
        |value| serde_json::from_value(value.clone()).map_err(message),
    )
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}
