//! Game directory, settings, install and restore commands, and the shell integrations around them.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use engine::kit::{self, Locale};
use install::{InstallProgress, InstallRequest, LanguageChoice, RestoreRequest};
use serde_json::{Value, json};

use super::{Backend, Reply, empty, jobs::JobContext, raw, str_field};

const ASSOC_PROG_ID: &str = "GTA5FontPack.gtakit";
const CLASSES: &str = r"HKCU\Software\Classes";

impl Backend {
    pub fn settings(&self, body: &Value) -> Reply {
        let language = body
            .get("language")
            .map(|value| {
                let language = value.as_str().unwrap_or_default();
                LanguageChoice::parse(language)
                    .map_err(|_| format!("Unsupported language: {language}"))
            })
            .transpose()?;
        let verify = body
            .get("verifyGameFiles")
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| "verifyGameFiles must be a boolean".to_owned())
            })
            .transpose()?;
        if let Some(on) = body.get("redMode") {
            let on = on.as_bool().ok_or("redMode must be a boolean")?;
            let _guard = self.lock();
            install::set_red_mode(self.home(), on).map_err(|e| e.to_string())?;
        }
        if language.is_none() && verify.is_none() {
            if body.get("redMode").is_none() {
                return Err("Unsupported language: ".into());
            }
            self.push_state();
            return raw(&json!({ "redMode": install::load_red_mode(self.home()) }));
        }
        let (resolved, verify) = {
            let _guard = self.lock();
            install::update_settings(self.home(), language, verify).map_err(|e| e.to_string())?
        };
        self.push_state();
        raw(&json!({ "language": resolved.language.as_str(), "verifyGameFiles": verify }))
    }

    /// `POST /api/game`: accepts the directory or the exe inside it.
    pub fn set_game(&self, path: &str) -> Reply {
        let trimmed = strip_exe(path);
        if trimmed.is_empty() || !install::has_game_exe(Path::new(trimmed)) {
            return Err("这个目录里没有 GTA5_Enhanced.exe".into());
        }
        let dir = PathBuf::from(trimmed);
        let mut inner = self.lock();
        if self.jobs.running() {
            return Err("另一项任务还在进行中".into());
        }
        let mut saved = install::load_state(&self.backup_dir());
        saved.game_dir = Some(trimmed.to_owned());
        install::save_state(&self.backup_dir(), &saved).map_err(|e| e.to_string())?;
        inner.game_dir = Some(dir);
        drop(inner);
        self.push_state();
        raw(&json!({ "dir": trimmed }))
    }

    pub fn pick_game(&self) -> Reply {
        let start = self.lock().game_dir.clone().or_else(|| self.steam.clone());
        let title = "选择 GTA V 增强版的 GTA5_Enhanced.exe";
        match self
            .host
            .pick_file(title, "GTA5_Enhanced.exe", &["exe"], start.as_deref())
        {
            Some(file) => self.set_game(&file.display().to_string()),
            None => raw(&json!({ "cancelled": true })),
        }
    }

    /// Keys present and a game directory chosen (`ie`).
    fn ready_game(&self) -> Result<PathBuf, String> {
        if self.keys().is_err() {
            return Err(format!(
                "缺少 GTA V 密钥文件（{}）",
                install::KEY_FILES.join("、")
            ));
        }
        self.lock()
            .game_dir
            .clone()
            .filter(|dir| install::has_game_exe(dir))
            .ok_or_else(|| "请先选择游戏目录".to_owned())
    }

    pub fn install(self: &Arc<Self>, body: &Value) -> Reply {
        let game_dir = self.ready_game()?;
        if self.jobs.font_busy() {
            return Err("A custom font task is running".into());
        }
        let kits = self.kits()?;
        let wanted: Vec<String> = body
            .get("kits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let kit_ids = kits
            .iter()
            .filter(|k| wanted.contains(&k.id))
            .map(|k| k.id.clone())
            .collect();
        let params = install_params(&kits, body.get("params"))?;
        let request = InstallRequest {
            home_dir: self.home().to_path_buf(),
            game_dir,
            kit_ids,
            extra_kits: Vec::new(),
            params,
            locale: self.locale(),
            vanilla_dir: self.options.vanilla_dir.clone(),
            key_container: self.options.key_container.clone(),
            product_version: Some(update::DEFAULT_VERSION.to_owned()),
            skip_process_check: false,
            verify_game_files: install::load_settings(self.home()).1,
            crash_point: None,
        };
        let backend = Arc::clone(self);
        self.start_job("install", "安装".into(), move |job| {
            backend.refuse_while_playing()?;
            run_install(job, &request)
        })
    }

    /// Checked before the first step, so a refusal never marks the game folder as touched.
    fn refuse_while_playing(&self) -> Result<(), String> {
        if self.process.is_game_running_fresh() {
            return Err("游戏正在运行，请先关闭游戏和 Rockstar 启动器".into());
        }
        Ok(())
    }

    pub fn restore(self: &Arc<Self>) -> Reply {
        let game_dir = self.ready_game()?;
        let request = RestoreRequest {
            home_dir: self.home().to_path_buf(),
            game_dir,
            skip_process_check: false,
            verify_game_files: install::load_settings(self.home()).1,
        };
        let backend = Arc::clone(self);
        self.start_job("restore", "还原原版".into(), move |job| {
            backend.refuse_while_playing()?;
            job.step("还原原版 update.rpf 和 rpf.cache", |job| {
                let outcome =
                    install::restore(&request, Some(&|p: InstallProgress| job.log(p.message)))
                        .map_err(|e| e.to_string())?;
                job.warnings(&outcome.warnings);
                Ok(())
            })?;
            Ok(Value::Null)
        })
    }

    pub fn reveal(&self, body: &Value) -> Reply {
        let target = match str_field(body, "what") {
            Some("game") => self.lock().game_dir.clone(),
            Some("guide") => Some(self.home().join("组件制作说明")),
            Some("kit") => {
                let id = str_field(body, "id");
                let kits = self.kits().unwrap_or_default();
                Some(
                    kits.into_iter()
                        .find(|k| Some(k.id.as_str()) == id)
                        .map_or_else(|| self.kits_dir(), |k| k.dir),
                )
            }
            _ => Some(self.kits_dir()),
        };
        if let Some(dir) = target.filter(|d| d.is_dir()) {
            self.host.open_path(&dir);
        }
        empty()
    }

    pub fn assoc(&self, body: &Value) -> Reply {
        let exe = self
            .options
            .gui_exe
            .clone()
            .ok_or("开发模式下不能设置文件关联")?;
        if body.get("on").is_some_and(truthy) {
            let exe = exe.display();
            for (key, value) in [
                (format!(r"{CLASSES}\.gtakit"), ASSOC_PROG_ID.to_owned()),
                (
                    format!(r"{CLASSES}\{ASSOC_PROG_ID}"),
                    "GTA5 字体包 kit".to_owned(),
                ),
                (
                    format!(r"{CLASSES}\{ASSOC_PROG_ID}\DefaultIcon"),
                    format!("\"{exe}\",0"),
                ),
                (
                    format!(r"{CLASSES}\{ASSOC_PROG_ID}\shell\open\command"),
                    format!("\"{exe}\" \"%1\""),
                ),
            ] {
                reg(&["add", &key, "/ve", "/d", &value, "/f"]);
            }
        } else {
            reg(&["delete", &format!(r"{CLASSES}\{ASSOC_PROG_ID}"), "/f"]);
            let ext = format!(r"{CLASSES}\.gtakit");
            if reg(&["query", &ext, "/ve"]).is_some_and(|out| out.contains(ASSOC_PROG_ID)) {
                reg(&["delete", &ext, "/f"]);
            }
        }
        self.lock().assoc = None;
        self.push_state();
        empty()
    }

    pub(super) fn assoc_status(&self) -> Value {
        if let Some(status) = self.lock().assoc.clone() {
            return status;
        }
        let status = match &self.options.gui_exe {
            Some(exe) => {
                let key = format!(r"{CLASSES}\{ASSOC_PROG_ID}\shell\open\command");
                let on = reg(&["query", &key, "/ve"]).is_some_and(|out| {
                    out.to_lowercase()
                        .contains(&exe.display().to_string().to_lowercase())
                });
                json!({ "available": true, "on": on })
            }
            None => json!({ "available": false, "on": false }),
        };
        self.lock().assoc = Some(status.clone());
        status
    }

    pub(super) fn locale(&self) -> Locale {
        Locale::parse(install::load_language(self.home()).language.as_str()).unwrap_or_default()
    }
}

fn run_install(job: &JobContext, request: &InstallRequest) -> Result<Value, String> {
    let current: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::default();
    let on_progress = |p: InstallProgress| {
        job.log(p.message);
        if let Some(label) = step_label(p.stage) {
            let mut current = current
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *current != Some(label) {
                if *current == Some(VERIFY_STEP) {
                    job.progress(1, 1);
                }
                *current = Some(label);
                job.begin_step(label);
            }
        }
    };
    let outcome = install::install(request, Some(&on_progress));
    job.finish_step(outcome.is_ok());
    let outcome = outcome.map_err(|e| e.to_string())?;
    job.warnings(&outcome.warnings);
    if outcome.unchanged {
        return Ok(json!({ "unchanged": true }));
    }
    Ok(Value::Null)
}

/// Node hashes the exe and any unverified archive in this step and shows it at 100% when done.
const VERIFY_STEP: &str = "核对游戏版本";

/// Node's step names for the stages the Rust transaction reports.
fn step_label(stage: &str) -> Option<&'static str> {
    match stage {
        "backup" => Some(VERIFY_STEP),
        "compose" => Some("合成游戏文件"),
        "commit" => Some("写入游戏目录"),
        _ => None,
    }
}

/// Checks the recipe and the colors among the install parameters; the kits check the rest. The
/// window also sends settings of kits that are gone or need a key. Those are left out: the saved
/// state keeps them.
fn install_params(
    kits: &[kit::Kit],
    params: Option<&Value>,
) -> Result<BTreeMap<String, Value>, String> {
    let mut out = BTreeMap::new();
    let Some(Value::Object(params)) = params else {
        return Ok(out);
    };
    for (name, value) in params {
        let accepted = if name == "font_custom" {
            let recipe: features::font_custom::Recipe =
                serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            features::font_custom::validate_recipe(&recipe).map_err(|e| e.to_string())?;
            serde_json::to_value(&recipe).map_err(|e| e.to_string())?
        } else {
            let mut params = kits.iter().flat_map(|k| &k.params);
            let Some(param) = params.find(|p| p.id == *name) else {
                continue;
            };
            if param.param_type == kit::ParamType::Color {
                let color = kit::parse_color_value(value)
                    .ok_or_else(|| format!("颜色值无效：{}", js_text(value)))?;
                json!(color)
            } else {
                value.clone()
            }
        };
        out.insert(name.clone(), accepted);
    }
    Ok(out)
}

fn js_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(js_text).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
}

fn strip_exe(path: &str) -> &str {
    let lower = path.to_ascii_lowercase();
    for sep in ['\\', '/'] {
        let suffix = format!("{sep}gta5_enhanced.exe");
        if lower.ends_with(&suffix) {
            return &path[..path.len() - suffix.len()];
        }
    }
    path
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
        && value.as_f64() != Some(0.0)
        && value.as_str() != Some("")
}

fn reg(args: &[&str]) -> Option<String> {
    let mut command = Command::new("reg");
    command.args(args);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let output = command.output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn settings_of_hidden_kits_do_not_stop_an_install() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("hud");
        std::fs::create_dir_all(&dir).unwrap();
        let raw = r#"{"id":"hud","name":"hud","config":{},"params":[{"id":"rank","label":"rank","default":[1,2,3]}]}"#;
        std::fs::write(dir.join("kit.json"), raw).unwrap();
        let kits = kit::scan_kits_dir(home.path(), None).unwrap();

        let sent = json!({"rank": "#040506", "cars_colors": [], "cars_style": {}, "weapons": {}});
        let params = install_params(&kits, Some(&sent)).unwrap();
        assert_eq!(params.keys().collect::<Vec<_>>(), ["rank"]);
        assert!(install_params(&kits, Some(&json!({"rank": []}))).is_err());
    }
}
