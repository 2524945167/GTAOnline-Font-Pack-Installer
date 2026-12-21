//! `trafficCars` generator configuration builder (`trafficCarsConfig191`).

use std::collections::{BTreeMap, HashMap, HashSet};

use engine::kit::{Kit, KitError};
use serde_json::{Map, Value, json};

use super::catalog::{read_json_file, traffic_catalog, traffic_dispatch_catalog};

pub const POP_GROUPS_FILE: &str = "update.rpf/x64/levels/gta5/popgroups.ymt";

struct CatalogVehicle {
    pack: Option<String>,
    cycle: bool,
}

struct SelectedModel {
    id: String,
    pack: Option<String>,
    cycle: bool,
}

/// Builds the `popVehicles` and `carStyles` operation configs for `generator: "trafficCars"`.
pub fn build_traffic_cars_config(
    params: &BTreeMap<String, Value>,
    kit: &Kit,
) -> Result<Map<String, Value>, KitError> {
    let by_id = load_vehicle_index(kit)?;
    let cars_list = extract_string_list(params.get("cars_list"));
    let models: Vec<SelectedModel> = cars_list
        .into_iter()
        .filter_map(|id| {
            let info = by_id.get(&id)?;
            Some(SelectedModel {
                id,
                pack: info.pack.clone(),
                cycle: info.cycle,
            })
        })
        .collect();
    if models.is_empty() {
        return Err(KitError::GeneratorFailed {
            generator: "trafficCars".into(),
            message: "自定义车型：至少要选 1 辆车".into(),
        });
    }

    let default_cars = default_cars_set(kit);
    let custom_cars =
        models.len() != default_cars.len() || models.iter().any(|m| !default_cars.contains(&m.id));
    let dispatch_catalog = traffic_dispatch_catalog(kit)?;
    let (cops, dispatch_cfg) = build_dispatch_config(params, &dispatch_catalog)?;

    let mut config = Map::new();
    if custom_cars || dispatch_cfg.is_some() {
        let model_json: Vec<Value> = models
            .iter()
            .map(|m| json!({"id": m.id, "pack": m.pack, "cycle": m.cycle}))
            .collect();
        config.insert(
            "popVehicles".into(),
            json!({
                "file": POP_GROUPS_FILE,
                "data": kit.dir.join("data"),
                "models": model_json,
                "customCars": custom_cars,
                "dispatch": dispatch_cfg,
            }),
        );
    }

    if let Some(styles_cfg) =
        build_car_styles_config(params, kit, &models, &dispatch_catalog, &cops)?
    {
        config.insert("carStyles".into(), styles_cfg);
    }
    Ok(config)
}

fn load_vehicle_index(kit: &Kit) -> Result<HashMap<String, CatalogVehicle>, KitError> {
    let catalog = traffic_catalog(kit)?;
    let mut map = HashMap::new();
    if let Some(list) = catalog.get("vehicles").and_then(Value::as_array) {
        for item in list {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let pack = item.get("pack").and_then(Value::as_str).map(str::to_owned);
            let cycle = item.get("class").and_then(Value::as_str) == Some("cycle");
            map.insert(id.to_owned(), CatalogVehicle { pack, cycle });
        }
    }
    Ok(map)
}

fn default_cars_set(kit: &Kit) -> HashSet<String> {
    kit.params
        .iter()
        .find(|p| p.id == "cars_list")
        .map(|p| extract_string_list(Some(&p.default)).into_iter().collect())
        .unwrap_or_default()
}

fn build_dispatch_config(
    params: &BTreeMap<String, Value>,
    catalog: &Value,
) -> Result<(HashSet<String>, Option<Value>), KitError> {
    let defaults = extract_string_list(catalog.get("defaults"));
    let default_set: HashSet<&str> = defaults.iter().map(String::as_str).collect();
    let legacy_models = extract_string_list(catalog.pointer("/legacySelection/models"));
    let legacy_defaults = extract_string_list(catalog.pointer("/legacySelection/defaults"));
    let requested = match params.get("cops_list") {
        Some(v) => extract_string_list(Some(v)),
        None => defaults.clone(),
    };
    let is_legacy = requested.len() == legacy_models.len()
        && legacy_models.iter().all(|id| requested.contains(id));
    let source = if is_legacy {
        &legacy_defaults
    } else {
        &requested
    };
    let cops_set: HashSet<String> = source
        .iter()
        .filter(|id| default_set.contains(id.as_str()))
        .cloned()
        .collect();
    if cops_set.len() == defaults.len() {
        return Ok((cops_set, None));
    }
    let police = catalog
        .get("classes")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|c| c.get("id").and_then(Value::as_str) == Some("police"))
        })
        .ok_or_else(|| KitError::GeneratorFailed {
            generator: "trafficCars".into(),
            message: "派遣目录缺少 police 分类".into(),
        })?;
    // Only police cars are applied, as in 1.2.2; a list without any keeps the vanilla dispatch.
    let regular: Vec<String> = extract_string_list(police.get("models"))
        .into_iter()
        .filter(|id| cops_set.contains(id))
        .collect();
    if regular.is_empty() {
        return Ok((cops_set, None));
    }
    let police_sets = extract_string_list(police.get("dispatchSets"));
    Ok((
        cops_set,
        Some(json!({ "cops": regular, "policeSets": police_sets })),
    ))
}

fn build_car_styles_config(
    params: &BTreeMap<String, Value>,
    kit: &Kit,
    models: &[SelectedModel],
    dispatch_catalog: &Value,
    cops: &HashSet<String>,
) -> Result<Option<Value>, KitError> {
    let styles_map = params
        .get("cars_style")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let colors = params
        .get("cars_colors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    validate_style_color_refs(&styles_map, &colors)?;

    let styled = collect_styled_models(models, dispatch_catalog, cops, &styles_map);
    if styled.is_empty() {
        return Ok(None);
    }

    let sources = read_json_file(&kit.dir.join("data/appearance-sources.json"))?;
    let routes = sources.get("routes").and_then(Value::as_object);
    let mounted = sources
        .get("mounted")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let styled_models: Vec<Value> = styled
        .into_iter()
        .map(|(id, pack, style)| {
            let target = routes
                .and_then(|r| r.get(&id))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| pack.clone());
            json!({"id": id, "pack": pack, "target": target, "style": style})
        })
        .collect();
    Ok(Some(json!({
        "data": kit.dir.join("data"),
        "mounted": mounted,
        "colors": colors,
        "models": styled_models,
    })))
}

fn collect_styled_models(
    models: &[SelectedModel],
    dispatch_catalog: &Value,
    cops: &HashSet<String>,
    styles_map: &Map<String, Value>,
) -> Vec<(String, Option<String>, Value)> {
    let mut candidates: Vec<(String, Option<String>)> = models
        .iter()
        .map(|m| (m.id.clone(), m.pack.clone()))
        .collect();
    let model_ids: HashSet<&str> = models.iter().map(|m| m.id.as_str()).collect();
    if let Some(vehicles) = dispatch_catalog.get("vehicles").and_then(Value::as_array) {
        for v in vehicles {
            let Some(id) = v.get("id").and_then(Value::as_str) else {
                continue;
            };
            if cops.contains(id) && !model_ids.contains(id) {
                let pack = v.get("pack").and_then(Value::as_str).map(str::to_owned);
                candidates.push((id.to_owned(), pack));
            }
        }
    }
    candidates
        .into_iter()
        .filter_map(|(id, pack)| {
            let style = styles_map.get(&id)?;
            style
                .as_object()
                .is_some_and(|o| !o.is_empty())
                .then(|| (id, pack, style.clone()))
        })
        .collect()
}

fn validate_style_color_refs(
    styles: &Map<String, Value>,
    colors: &[Value],
) -> Result<(), KitError> {
    let color_ids: HashSet<&str> = colors
        .iter()
        .filter_map(|c| c.get("id").and_then(Value::as_str))
        .collect();
    for (id, style) in styles {
        let Some(rows) = style.get("colors").and_then(Value::as_array) else {
            continue;
        };
        for row in rows {
            let Some(slots) = row.as_array() else {
                continue;
            };
            for slot in slots {
                if let Some(custom_id) = slot.as_str()
                    && !color_ids.contains(custom_id)
                {
                    return Err(KitError::InvalidVehicleStyles(format!(
                        "{id} 引用了不存在的自定义颜色 {custom_id}"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn extract_string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
