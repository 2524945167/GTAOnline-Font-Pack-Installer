use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::{Map, Value};

use super::{
    error::KitError,
    locale::{KitTextTable, LocalizedText},
    model::{
        Kit, ParamDef, ParamOption, ParamType, Placement, check_compatibility, is_valid_kit_id,
    },
    paths::resolve_config,
};

#[derive(Deserialize)]
struct RawOption {
    id: String,
    label: Value,
}

#[derive(Deserialize)]
struct RawParam {
    id: String,
    #[serde(default)]
    label: Option<Value>,
    #[serde(rename = "type", default)]
    param_type: Option<ParamType>,
    #[serde(default)]
    default: Value,
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    max: Option<f64>,
    #[serde(default)]
    step: Option<f64>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    advanced: bool,
    #[serde(default)]
    alpha: Option<bool>,
    #[serde(default)]
    catalog: Option<String>,
    #[serde(default)]
    appearance: Option<String>,
    #[serde(default)]
    options: Vec<RawOption>,
}

/// Parses a `kit.json` object, applying `kit191` normalization, `kit:` path resolution, and `rn`.
pub fn parse_kit_json(
    raw: Value,
    dir: PathBuf,
    kit_text: Option<&KitTextTable>,
) -> Result<Kit, KitError> {
    let Some(obj) = raw.as_object() else {
        return Err(KitError::InvalidKitId(dir.display().to_string()));
    };
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| is_valid_kit_id(s))
        .ok_or_else(|| KitError::InvalidKitId(dir.display().to_string()))?
        .to_string();
    let placement = parse_placement(obj, &dir)?;
    let no_config = Map::new();
    let raw_config = match obj.get("config") {
        None => &no_config,
        Some(value) => value
            .as_object()
            .ok_or_else(|| KitError::InvalidKitConfig(id.clone()))?,
    };

    let name = LocalizedText::from_json_value(obj.get("name"), &id, "name")?
        .with_kit_text(&id, 0, kit_text);
    let desc = LocalizedText::from_json_value(obj.get("desc"), &id, "desc")?
        .with_kit_text(&id, 1, kit_text);

    // Strip legacy `tip` by intentionally ignoring it.
    let alpha_ids = infer_hud_color_alpha_ids(raw_config);
    let mut params = parse_params(obj.get("params"), &id, &alpha_ids)?;
    if id == "base" {
        ensure_base_font_size_params(&mut params);
    }

    let config = resolve_config(raw_config, &dir)?;

    let min_installer = opt_string(obj, "minInstaller").unwrap_or_else(|| "1.0.0".to_string());
    let generator = opt_string(obj, "generator");
    let problem = check_compatibility(&min_installer, &config, generator.as_deref());

    let mut kit = build_kit(
        id,
        name,
        desc,
        min_installer,
        generator,
        params,
        config,
        obj,
        dir,
        problem,
    );
    kit.placement = placement;
    Ok(kit)
}

fn parse_placement(obj: &Map<String, Value>, dir: &Path) -> Result<Option<Placement>, KitError> {
    obj.get("placement")
        .filter(|v| !v.is_null())
        .map(|value| {
            serde_json::from_value(value.clone()).map_err(|source| KitError::Json {
                path: dir.join("kit.json"),
                source,
            })
        })
        .transpose()
}

#[allow(clippy::too_many_arguments)]
fn build_kit(
    id: String,
    name: LocalizedText,
    desc: LocalizedText,
    min_installer: String,
    generator: Option<String>,
    params: Vec<ParamDef>,
    config: Map<String, Value>,
    obj: &Map<String, Value>,
    dir: PathBuf,
    problem: Option<String>,
) -> Kit {
    Kit {
        id,
        name,
        desc,
        version: obj.get("version").and_then(Value::as_u64).unwrap_or(1),
        min_installer,
        group: opt_string(obj, "group"),
        order: obj.get("order").and_then(Value::as_f64).unwrap_or(0.0),
        required: opt_bool(obj, "required"),
        external: opt_bool(obj, "external"),
        online: opt_bool(obj, "online"),
        format: obj.get("format").and_then(Value::as_u64).unwrap_or(1),
        auto_install: opt_bool(obj, "autoInstall"),
        placement: None,
        tags: opt_string_vec(obj, "tags"),
        night_baseline: obj
            .get("nightBaseline")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        priority: imported_at(&dir),
        exclusive: opt_string(obj, "exclusive"),
        conflicts: opt_string_vec(obj, "conflicts"),
        default: opt_bool(obj, "default"),
        game: opt_string(obj, "game"),
        generator,
        params,
        config,
        parent: opt_string(obj, "parent"),
        section: opt_string(obj, "section"),
        replaces: opt_string_vec(obj, "replaces"),
        patch: opt_bool(obj, "patch"),
        dir,
        problem,
    }
}

fn opt_string(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn opt_bool(obj: &Map<String, Value>, key: &str) -> bool {
    obj.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn opt_string_vec(obj: &Map<String, Value>, key: &str) -> Vec<String> {
    obj.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn infer_hud_color_alpha_ids(config: &Map<String, Value>) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let Some(hud) = config.get("hudColors").and_then(Value::as_object) else {
        return ids;
    };
    for value in hud.values() {
        if let Some(name) = value.as_str().and_then(extract_template_param) {
            ids.insert(name.to_string());
        }
    }
    ids
}

pub(crate) fn extract_template_param(text: &str) -> Option<&str> {
    let inner = text.strip_prefix("{{")?.strip_suffix("}}")?;
    if !inner.is_empty()
        && inner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        Some(inner)
    } else {
        None
    }
}

fn parse_params(
    raw: Option<&Value>,
    kit_id: &str,
    alpha_ids: &BTreeSet<String>,
) -> Result<Vec<ParamDef>, KitError> {
    let Some(list) = raw.and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let raw_param: RawParam =
            serde_json::from_value(entry.clone()).map_err(|source| KitError::Json {
                path: PathBuf::from(kit_id),
                source,
            })?;
        let label = LocalizedText::from_json_value(raw_param.label.as_ref(), kit_id, "label")?;
        let alpha = match raw_param.param_type {
            None => raw_param
                .alpha
                .unwrap_or_else(|| alpha_ids.contains(&raw_param.id)),
            Some(_) => raw_param.alpha.unwrap_or(false),
        };
        let options = raw_param
            .options
            .into_iter()
            .map(|option| {
                let label = LocalizedText::from_json_value(Some(&option.label), kit_id, "label")?;
                Ok(ParamOption {
                    id: option.id,
                    label,
                })
            })
            .collect::<Result<_, KitError>>()?;
        out.push(ParamDef {
            id: raw_param.id,
            label,
            param_type: raw_param.param_type.unwrap_or(ParamType::Color),
            default: raw_param.default,
            min: raw_param.min,
            max: raw_param.max,
            step: raw_param.step,
            unit: raw_param.unit,
            advanced: raw_param.advanced,
            alpha,
            catalog: raw_param.catalog,
            appearance: raw_param.appearance,
            options,
        });
    }
    Ok(out)
}

/// Injects/normalizes `bodyFontPercent` and `enFontPercent` on the `base` kit (`kit191`).
fn ensure_base_font_size_params(params: &mut Vec<ParamDef>) {
    let specs = [
        (
            "bodyFontPercent",
            LocalizedText::from_map(
                "中文字号",
                "Chinese text size",
                "中国語の文字サイズ",
                "중국어 글자 크기",
            ),
        ),
        (
            "enFontPercent",
            LocalizedText::from_map(
                "英文字号",
                "English text size",
                "英語の文字サイズ",
                "영문 글자 크기",
            ),
        ),
    ];
    let existing = std::mem::take(params);
    let mut matched = Vec::new();
    for item in existing {
        if specs.iter().any(|(id, _)| *id == item.id) {
            matched.push(item);
        } else {
            params.push(item);
        }
    }
    for (id, label) in specs {
        let old = matched.iter().find(|p| p.id == id);
        params.push(ParamDef {
            id: id.to_string(),
            label,
            param_type: old.map_or(ParamType::Number, |p| p.param_type),
            default: old
                .filter(|p| !p.default.is_null())
                .map_or_else(|| Value::from(100), |p| p.default.clone()),
            min: old.and_then(|p| p.min).or(Some(85.0)),
            max: old.and_then(|p| p.max).or(Some(115.0)),
            step: old.and_then(|p| p.step).or(Some(5.0)),
            unit: old
                .and_then(|p| p.unit.clone())
                .or_else(|| Some("%".to_string())),
            advanced: old.is_some_and(|p| p.advanced),
            alpha: old.is_some_and(|p| p.alpha),
            catalog: old.and_then(|p| p.catalog.clone()),
            appearance: old.and_then(|p| p.appearance.clone()),
            options: Vec::new(),
        });
    }
}

/// Marker file an import writes into the kit folder, holding the import time in ms.
pub const IMPORTED_FILE: &str = ".imported";

fn imported_at(dir: &Path) -> u64 {
    std::fs::read_to_string(dir.join(IMPORTED_FILE))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}
