use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use engine::{
    compose::{self, Error, Originals, Output},
    kit::{self, Locale},
};
use rage::crypto::NgKeys;
use serde_json::Value;

use crate::{REGISTRY, generators::Generator};

/// Returns the combined operation registry covering all supported kit operations.
#[must_use]
pub fn full_registry() -> engine::ops::Registry {
    REGISTRY.with(crate::gfx::REGISTRY)
}

/// Applies kit parameters, runs generators, and attaches the night-lighting baseline.
pub fn prepare_kits(
    selected: &[kit::Kit],
    params: &BTreeMap<String, Value>,
    locale: Locale,
) -> Result<Vec<kit::Kit>, kit::KitError> {
    let mut prepared = kit::apply_params(selected, params, locale, &Generator)?;
    for item in &mut prepared {
        crate::generators::with_night_baseline(item);
    }
    Ok(prepared)
}

/// Schedules the dynamic custom-font generation operation when selected kits require it.
pub fn schedule_font_custom(
    home: &Path,
    kits: &[kit::Kit],
    params: &mut BTreeMap<String, Value>,
    trusted_update: Option<engine::baseline::FileIdentity>,
) -> Result<Option<engine::ops::Scheduled>, Error> {
    crate::font_custom::operation::schedule(home, kits, params, trusted_update)
}

pub fn compose_home(
    home: &Path,
    game: &Path,
    ids: &[String],
    overrides: &[String],
    destination: &Path,
    container: Option<&Path>,
) -> Result<Output, Error> {
    let catalog = kit::scan_kits_dir(&home.join("kits"), None)?;
    for id in ids {
        if !catalog.iter().any(|item| item.id == *id) {
            return Err(kit::KitError::InvalidKitId(id.clone()).into());
        }
    }
    let selected_catalog: Vec<_> = catalog
        .into_iter()
        .filter(|item| ids.contains(&item.id))
        .collect();
    let selected: Vec<_> = kit::select_cli(&selected_catalog, Some(ids), None)
        .into_iter()
        .cloned()
        .collect();
    let mut params = stored_params(home)?;
    for arg in overrides {
        let (name, value) = kit::parse_cli_set_arg(arg, &selected_catalog)?;
        params.insert(name, value);
    }
    let mut prepared = kit::apply_params(&selected, &params, Locale::ZhCn, &Generator)?;
    for item in &mut prepared {
        crate::generators::with_night_baseline(item);
    }
    let inputs = original_inputs(home, game, container)?;
    let custom = crate::font_custom::operation::schedule(home, &prepared, &mut params, None)?;
    compose::compose_with_operation(
        REGISTRY.with(crate::gfx::REGISTRY),
        &prepared,
        &params,
        &inputs,
        destination,
        custom,
    )
}

fn stored_state(home: &Path) -> Result<Value, Error> {
    let path = home.join("backup/state.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(error) => return Err(Error::File(path, error)),
    };
    let raw = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    Ok(serde_json::from_slice(raw)?)
}

fn stored_params(home: &Path) -> Result<BTreeMap<String, Value>, Error> {
    Ok(stored_state(home)?
        .get("params")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect())
}

pub fn original_inputs(
    home: &Path,
    game: &Path,
    container: Option<&Path>,
) -> Result<Originals, Error> {
    let backup = home.join("backup");
    let from_backup = ["update.rpf", "update2.rpf", "rpf.cache"]
        .iter()
        .all(|name| backup.join(name).is_file());
    let archive_dir = if from_backup {
        backup.clone()
    } else {
        game.join("update")
    };
    let cache_dir = if from_backup { backup } else { game.into() };
    let common = game.join("common.rpf");
    let mut additional = compose::additional_archives(game)?;
    let state = stored_state(home)?;
    for (name, path) in &mut additional {
        if let Some(record) = state["archiveBackups"].get(name) {
            let saved = home.join("backup").join(name);
            let expected: engine::baseline::FileStamp =
                serde_json::from_value(record["stamp"].clone())?;
            if !expected.matches(
                engine::baseline::FileStamp::from_path(&saved)
                    .map_err(|error| engine::ops::Error::Invalid(error.to_string()))?,
            ) {
                return Err(engine::ops::Error::Invalid(format!("原版备份已损坏：{name}")).into());
            }
            *path = saved;
        }
    }
    Ok(Originals {
        additional,
        update: archive_dir.join("update.rpf"),
        update2: archive_dir.join("update2.rpf"),
        cache: cache_dir.join("rpf.cache"),
        common: common.is_file().then_some(common),
        keys: Arc::new(load_keys(home, container)?),
        read_only: vec![home.into(), game.into()],
    })
}

fn load_keys(home: &Path, container: Option<&Path>) -> Result<NgKeys, rage::crypto::Error> {
    if let Some(path) = container {
        return NgKeys::from_container(path);
    }
    if let Some(path) = env::var_os("RUST_ORACLE_CONTAINER") {
        return NgKeys::from_container(PathBuf::from(path));
    }
    for name in ["GTA5增强版字体包安装器.exe", "GTA5字体包安装器.exe"] {
        let path = home.join(name);
        if path.is_file() {
            return NgKeys::from_container(path);
        }
    }
    NgKeys::from_environment()
}
