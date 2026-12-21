//! `worker <build-config.json>`: the legacy direct compose entry. The file is a merged kit config
//! plus run settings, as the Node installer handed it to its worker process.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use engine::{
    compose::{self, Error, Originals, Output},
    kit::{self, KitError},
};
use rage::crypto::NgKeys;
use serde_json::{Value, json};

use crate::{REGISTRY, gfx};

/// Run settings that are not kit operations.
const RUN_KEYS: [&str; 8] = [
    "source",
    "inputs",
    "out",
    "gameDir",
    "cacheDir",
    "dumpEdits",
    "fontWorker",
    "installReuse",
];
const PARAM_KEYS: [&str; 2] = ["bodyFontPercent", "enFontPercent"];

/// Composes the configuration in `config_file` into its `out` directory.
pub fn compose_worker_config(config_file: &Path, keys: Arc<NgKeys>) -> Result<Output, Error> {
    let text = fs::read_to_string(config_file).map_err(|e| Error::File(config_file.into(), e))?;
    let Value::Object(mut config) = serde_json::from_str(text.trim_start_matches('\u{feff}'))?
    else {
        return Err(invalid("配置文件必须是 JSON 对象"));
    };
    if config.contains_key("fontCustom") {
        return Err(invalid(
            "worker 配置不支持 fontCustom，请用 install 安装自定义字体",
        ));
    }
    let inputs = config.remove("inputs").unwrap_or_default();
    let input = |name: &str| inputs.get(name).and_then(Value::as_str).map(PathBuf::from);
    let (Some(update), Some(update2), Some(cache)) = (
        input("update.rpf"),
        input("update2.rpf"),
        input("rpf.cache"),
    ) else {
        return Err(invalid(
            "inputs 里要有 update.rpf、update2.rpf 和 rpf.cache",
        ));
    };
    let out = config.get("out").and_then(Value::as_str).map(PathBuf::from);
    let out = out.ok_or_else(|| invalid("缺少 out"))?;
    let params: BTreeMap<String, Value> = PARAM_KEYS
        .iter()
        .filter_map(|key| config.remove(*key).map(|v| ((*key).to_owned(), v)))
        .collect();
    let game = config
        .get("gameDir")
        .and_then(Value::as_str)
        .map(PathBuf::from);
    let additional = worker_archives(game.as_deref(), &inputs)?;
    RUN_KEYS.iter().for_each(|key| {
        config.remove(*key);
    });
    let dir = config_file.parent().unwrap_or(Path::new(".")).to_path_buf();
    let kit = kit::parse_kit_json(
        json!({ "id": "worker", "config": Value::Object(config) }),
        dir,
        None,
    )?;
    let originals = Originals {
        additional,
        update,
        update2,
        cache,
        common: input("common.rpf"),
        keys,
        read_only: game.into_iter().collect(),
    };
    compose::compose(
        REGISTRY.with(gfx::REGISTRY),
        &[kit],
        &params,
        &originals,
        &out,
    )
}

fn worker_archives(
    game: Option<&Path>,
    inputs: &Value,
) -> Result<BTreeMap<String, PathBuf>, Error> {
    let mut additional = game
        .map(compose::additional_archives)
        .transpose()?
        .unwrap_or_default();
    for (name, path) in inputs.as_object().into_iter().flatten() {
        if let Some(path) = path.as_str()
            && name.ends_with(".rpf")
            && !matches!(name.as_str(), "update.rpf" | "update2.rpf")
        {
            additional.insert(name.replace('\\', "/").to_lowercase(), PathBuf::from(path));
        }
    }
    Ok(additional)
}

fn invalid(message: &str) -> Error {
    KitError::InvalidKitConfig(format!("build-config.json：{message}")).into()
}
