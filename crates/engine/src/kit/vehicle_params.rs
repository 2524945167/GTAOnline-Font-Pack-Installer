//! Strongly typed validation for `vehicles`, `vehicleColors`, and `vehicleStyles` parameters.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{
    error::KitError,
    model::{Kit, ParamDef},
    params::json_to_i64,
};

/// Maximum number of vehicle IDs accepted by `vehicleList191`.
pub const MAX_VEHICLE_LIST: usize = 1000;
/// Maximum number of custom colors accepted by `vehicleColors191`.
pub const MAX_CUSTOM_COLORS: usize = 32;
/// Maximum number of color groups per vehicle in `vehicleStyles191`.
pub const MAX_STYLE_COLORS: usize = 32;
/// Number of stock plate styles (IDs `0..=12`).
pub const PLATE_COUNT: usize = 13;

/// Validated custom vehicle color definition (`cars_colors` item).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CustomVehicleColor {
    pub id: String,
    pub rgb: String,
    #[serde(rename = "type")]
    pub color_type: String,
}

/// Single color slot in a 4-slot vehicle color group (`0..=222` or custom color ID).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum ColorSlot {
    Index(u8),
    Custom(String),
}

/// Validated per-vehicle appearance overrides (`cars_style` value).
/// Note: incoming `liveries` keys are explicitly ignored to match Node `vehicleStyles191`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct VehicleStyleEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<[ColorSlot; 4]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plates: Option<Vec<u8>>,
}

/// Validates and deduplicates a vehicle ID list while preserving input order (`vehicleList191`).
pub fn validate_vehicle_list(label: &str, value: &Value) -> Result<Vec<String>, KitError> {
    let Some(items) = value.as_array() else {
        return Err(KitError::InvalidVehicleList {
            label: label.to_string(),
        });
    };
    if items.len() > MAX_VEHICLE_LIST {
        return Err(KitError::InvalidVehicleList {
            label: label.to_string(),
        });
    }
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item.as_str() else {
            return Err(KitError::InvalidVehicleList {
                label: label.to_string(),
            });
        };
        if !is_valid_vehicle_id(id) {
            return Err(KitError::InvalidVehicleList {
                label: label.to_string(),
            });
        }
        if seen.insert(id) {
            out.push(id.to_string());
        }
    }
    Ok(out)
}

/// Validates custom vehicle colors against `data/color-stock.json` (`vehicleColors191`).
pub fn validate_vehicle_colors(
    kit: &Kit,
    value: &Value,
) -> Result<Vec<CustomVehicleColor>, KitError> {
    let Some(items) = value.as_array() else {
        return Err(KitError::InvalidVehicleColors("最多允许 32 种颜色".into()));
    };
    if items.len() > MAX_CUSTOM_COLORS {
        return Err(KitError::InvalidVehicleColors("最多允许 32 种颜色".into()));
    }
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let stock_types = load_color_stock_types(kit)?;
    let mut ids = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            return Err(KitError::InvalidVehicleColors(
                "颜色 ID 必须是 1–16 位小写字母或数字，且不能重复".into(),
            ));
        };
        let id = obj.get("id").and_then(Value::as_str).unwrap_or("");
        if !is_valid_color_id(id) || !ids.insert(id) {
            return Err(KitError::InvalidVehicleColors(
                "颜色 ID 必须是 1–16 位小写字母或数字，且不能重复".into(),
            ));
        }
        let rgb = obj.get("rgb").and_then(Value::as_str).unwrap_or("");
        if !is_valid_hex_rgb(rgb) {
            return Err(KitError::InvalidVehicleColors(format!(
                "{id} 的 RGB 必须是 #RRGGBB"
            )));
        }
        let color_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        if !stock_types.contains(color_type) {
            return Err(KitError::InvalidVehicleColors(format!(
                "{id} 的质感类型无效"
            )));
        }
        out.push(CustomVehicleColor {
            id: id.to_string(),
            rgb: rgb.to_string(),
            color_type: color_type.to_string(),
        });
    }
    Ok(out)
}

/// Validates per-vehicle appearance styles against `param.appearance` (`vehicleStyles191`).
pub fn validate_vehicle_styles(
    kit: &Kit,
    param: &ParamDef,
    value: &Value,
) -> Result<BTreeMap<String, VehicleStyleEntry>, KitError> {
    let Some(map) = value.as_object() else {
        return Err(KitError::InvalidVehicleStyles(
            "需要以车型为键的对象".into(),
        ));
    };
    if map.is_empty() {
        return Ok(BTreeMap::new());
    }
    let valid_vehicles = load_appearance_vehicle_ids(kit, param)?;
    let mut out = BTreeMap::new();
    for (id, style_val) in map {
        let Some(style_obj) = style_val.as_object() else {
            return Err(KitError::InvalidVehicleStyles(format!(
                "{id} 无效的车型或外观设置"
            )));
        };
        if !valid_vehicles.contains(id.as_str()) {
            return Err(KitError::InvalidVehicleStyles(format!(
                "{id} 无效的车型或外观设置"
            )));
        }
        let entry = parse_vehicle_style_entry(id, style_obj)?;
        if entry.colors.is_some() || entry.plates.is_some() {
            out.insert(id.clone(), entry);
        }
    }
    Ok(out)
}

fn parse_vehicle_style_entry(
    id: &str,
    obj: &Map<String, Value>,
) -> Result<VehicleStyleEntry, KitError> {
    let mut colors = None;
    let mut plates = None;
    for (field, val) in obj {
        match field.as_str() {
            "liveries" => {}
            "colors" => colors = Some(parse_style_colors(id, val)?),
            "plates" => plates = Some(parse_style_plates(id, val)?),
            _ => {
                return Err(KitError::InvalidVehicleStyles(format!(
                    "{id} 未知字段 {field}"
                )));
            }
        }
    }
    Ok(VehicleStyleEntry { colors, plates })
}

fn parse_style_colors(id: &str, val: &Value) -> Result<Vec<[ColorSlot; 4]>, KitError> {
    let err = || {
        KitError::InvalidVehicleStyles(format!(
            "{id} 需要 1–32 组颜色，每组 4 个 0–222 的索引或自定义颜色 ID"
        ))
    };
    let rows = val.as_array().ok_or_else(err)?;
    if rows.is_empty() || rows.len() > MAX_STYLE_COLORS {
        return Err(err());
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let slots = row.as_array().ok_or_else(err)?;
        if slots.len() != 4 {
            return Err(err());
        }
        let parsed = [
            parse_color_slot(&slots[0]).ok_or_else(err)?,
            parse_color_slot(&slots[1]).ok_or_else(err)?,
            parse_color_slot(&slots[2]).ok_or_else(err)?,
            parse_color_slot(&slots[3]).ok_or_else(err)?,
        ];
        out.push(parsed);
    }
    Ok(out)
}

fn parse_color_slot(val: &Value) -> Option<ColorSlot> {
    if let Some(s) = val.as_str() {
        return Some(ColorSlot::Custom(s.to_string()));
    }
    let idx = json_to_i64(val)?;
    if (0..223).contains(&idx) {
        Some(ColorSlot::Index(idx as u8))
    } else {
        None
    }
}

fn parse_style_plates(id: &str, val: &Value) -> Result<Vec<u8>, KitError> {
    let err = || KitError::InvalidVehicleStyles(format!("{id} 车牌编号超出范围或重复"));
    let items = val.as_array().ok_or_else(err)?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let idx = json_to_i64(item).ok_or_else(err)?;
        if !(0..PLATE_COUNT as i64).contains(&idx) {
            return Err(err());
        }
        let plate = idx as u8;
        if !seen.insert(plate) {
            return Err(err());
        }
        out.push(plate);
    }
    Ok(out)
}

fn load_color_stock_types(kit: &Kit) -> Result<BTreeSet<String>, KitError> {
    let path = kit.dir.join("data/color-stock.json");
    let raw = fs::read_to_string(&path).map_err(|source| KitError::Io {
        path: path.clone(),
        source,
    })?;
    let json: Value = serde_json::from_str(&raw).map_err(|source| KitError::Json {
        path: path.clone(),
        source,
    })?;
    let Some(types) = json.get("types").and_then(Value::as_object) else {
        return Err(KitError::InvalidVehicleColors(
            "color-stock.json 缺少 types".into(),
        ));
    };
    Ok(types.keys().cloned().collect())
}

fn load_appearance_vehicle_ids(kit: &Kit, param: &ParamDef) -> Result<BTreeSet<String>, KitError> {
    let rel = param
        .appearance
        .as_deref()
        .ok_or_else(|| KitError::InvalidVehicleStyles("缺少 appearance 配置路径".into()))?;
    let path = kit.dir.join(rel);
    let raw = fs::read_to_string(&path).map_err(|source| KitError::Io {
        path: path.clone(),
        source,
    })?;
    let json: Value = serde_json::from_str(&raw).map_err(|source| KitError::Json {
        path: path.clone(),
        source,
    })?;
    let Some(vehicles) = json.get("vehicles").and_then(Value::as_object) else {
        return Err(KitError::InvalidVehicleStyles(
            "appearance.json 缺少 vehicles".into(),
        ));
    };
    Ok(vehicles.keys().cloned().collect())
}

fn is_valid_vehicle_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_valid_color_id(id: &str) -> bool {
    (1..=16).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_valid_hex_rgb(rgb: &str) -> bool {
    let bytes = rgb.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit)
}
