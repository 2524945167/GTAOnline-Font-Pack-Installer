use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    error::KitError,
    locale::Locale,
    model::{GeneratorKind, Kit, ParamDef, ParamType},
    parse::extract_template_param,
    stats::validate_stats,
    vehicle_params::{validate_vehicle_colors, validate_vehicle_list, validate_vehicle_styles},
};

/// Interface for parametric config generators (`traffic`, `trafficCars`, `explosion`, `nightBoost`).
/// Concrete implementations live in the features crate.
pub trait ConfigGenerator {
    fn generate(
        &self,
        kind: GeneratorKind,
        kit: &Kit,
        params: &BTreeMap<String, Value>,
    ) -> Result<Map<String, Value>, KitError>;
}

/// Interface for applying the `withNightBaseline191` transform to `exclusive = "style"` kits.
/// Concrete implementation lives in the features crate.
pub trait NightBaseline {
    fn apply(&self, kit: &mut Kit);
}

/// Placeholder generator returning an empty config map; useful for static validation and tests.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopGenerator;

impl ConfigGenerator for NoopGenerator {
    fn generate(
        &self,
        _kind: GeneratorKind,
        _kit: &Kit,
        _params: &BTreeMap<String, Value>,
    ) -> Result<Map<String, Value>, KitError> {
        Ok(Map::new())
    }
}

/// Parses `#RRGGBB`, `#RRGGBBAA`, `RRGGBB[AA]`, or 3/4 integers separated by whitespace/commas (`nn`).
pub fn parse_color_str(input: &str) -> Option<Vec<u8>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut out = Vec::with_capacity(hex.len() / 2);
        for chunk in hex.as_bytes().as_chunks::<2>().0 {
            let s = std::str::from_utf8(chunk).ok()?;
            out.push(u8::from_str_radix(s, 16).ok()?);
        }
        return Some(out);
    }

    let parts: Vec<&str> = trimmed
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | '、'))
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    parts.into_iter().map(|p| p.parse::<u8>().ok()).collect()
}

/// Parses a color from either a JSON array of 3/4 byte integers or a color string.
pub fn parse_color_value(value: &Value) -> Option<Vec<u8>> {
    match value {
        Value::String(s) => parse_color_str(s),
        Value::Array(arr) if arr.len() == 3 || arr.len() == 4 => {
            arr.iter().map(json_to_u8).collect()
        }
        _ => None,
    }
}

/// Normalizes a color to `[r, g, b, a]`; forces alpha to `255` when `allow_alpha` is false.
pub fn normalize_color(value: &Value, allow_alpha: bool) -> Option<[u8; 4]> {
    let channels = parse_color_value(value)?;
    let a = if allow_alpha && channels.len() == 4 {
        channels[3]
    } else {
        255
    };
    Some([channels[0], channels[1], channels[2], a])
}

/// Validates Chinese/English font size percentage (85–115%, step 5) matching `fontSizePercent191`.
pub fn validate_font_size_percent(key: &str, value: &Value) -> Result<u32, KitError> {
    let Some(num) = json_to_i64(value) else {
        return Err(KitError::InvalidFontSizePercent(key.to_string()));
    };
    if !(85..=115).contains(&num) || num % 5 != 0 {
        return Err(KitError::InvalidFontSizePercent(key.to_string()));
    }
    Ok(num as u32)
}

/// Normalizes a switch parameter value (`bool`, `0`, or `1`) into `0` or `1`.
pub fn normalize_switch(label: &str, value: &Value) -> Result<u8, KitError> {
    match value {
        Value::Bool(b) => Ok(u8::from(*b)),
        _ => match json_to_i64(value) {
            Some(0) => Ok(0),
            Some(1) => Ok(1),
            _ => Err(KitError::InvalidSwitchValue {
                label: label.to_string(),
            }),
        },
    }
}

/// Validates and applies parameters to selected kits, substituting `{{param}}` or invoking generators (`Kl`).
pub fn apply_params(
    kits: &[Kit],
    raw_params: &BTreeMap<String, Value>,
    locale: Locale,
    generator: &dyn ConfigGenerator,
) -> Result<Vec<Kit>, KitError> {
    let mut out = Vec::with_capacity(kits.len());
    for kit in kits {
        out.push(apply_kit_params(kit, raw_params, locale, generator)?);
    }
    Ok(out)
}

fn apply_kit_params(
    kit: &Kit,
    raw_params: &BTreeMap<String, Value>,
    locale: Locale,
    generator: &dyn ConfigGenerator,
) -> Result<Kit, KitError> {
    if kit.params.is_empty() && kit.generator.is_none() {
        return Ok(kit.clone());
    }
    let mut template_vars: BTreeMap<String, Value> = BTreeMap::new();
    let mut resolved: BTreeMap<String, Value> = BTreeMap::new();

    for param in &kit.params {
        resolve_one_param(
            kit,
            param,
            raw_params,
            locale,
            &mut template_vars,
            &mut resolved,
        )?;
    }

    let mut updated = kit.clone();
    updated.config = match kit.generator.as_deref() {
        Some(gen_name) => {
            let kind = GeneratorKind::parse(gen_name)
                .ok_or_else(|| KitError::UnsupportedGenerator(gen_name.to_string()))?;
            generator.generate(kind, kit, &resolved)?
        }
        None => substitute_templates_map(&kit.config, &template_vars),
    };
    Ok(updated)
}

fn resolve_one_param(
    kit: &Kit,
    param: &ParamDef,
    raw_params: &BTreeMap<String, Value>,
    locale: Locale,
    template_vars: &mut BTreeMap<String, Value>,
    resolved: &mut BTreeMap<String, Value>,
) -> Result<(), KitError> {
    let label = param.label.resolve(locale);
    let input = pick_param_input(param, raw_params);
    match param.param_type {
        ParamType::Switch => {
            let bit = normalize_switch(label, input)?;
            resolved.insert(param.id.clone(), Value::from(bit));
            template_vars.insert(param.id.clone(), Value::Bool(bit != 0));
        }
        ParamType::Vehicles => {
            let list = validate_vehicle_list(label, input)?;
            resolved.insert(
                param.id.clone(),
                Value::Array(list.into_iter().map(Value::String).collect()),
            );
        }
        ParamType::VehicleColors => {
            let colors = validate_vehicle_colors(kit, input)?;
            let serialized = serde_json::to_value(colors)
                .map_err(|e| KitError::InvalidVehicleColors(e.to_string()))?;
            resolved.insert(param.id.clone(), serialized);
        }
        ParamType::VehicleStyles => {
            let styles = validate_vehicle_styles(kit, param, input)?;
            let serialized = serde_json::to_value(styles)
                .map_err(|e| KitError::InvalidVehicleStyles(e.to_string()))?;
            resolved.insert(param.id.clone(), serialized);
        }
        ParamType::VehicleHandling
        | ParamType::WeaponStats
        | ParamType::AmmoStats
        | ParamType::Number
        | ParamType::Choices
        | ParamType::Color => {
            let checked = match param.param_type {
                ParamType::Number => validate_number_param(param, label, input)?,
                ParamType::Choices => validate_choices(param, label, input)?,
                ParamType::Color => validate_color_param(param, label, input)?,
                kind => validate_stats(label, input, kind.stat_fields().map_or(&[], |f| f.1))?,
            };
            template_vars.insert(param.id.clone(), checked.clone());
            resolved.insert(param.id.clone(), checked);
        }
    }
    Ok(())
}

fn pick_param_input<'a>(param: &'a ParamDef, raw_params: &'a BTreeMap<String, Value>) -> &'a Value {
    match param.param_type {
        ParamType::VehicleStyles | ParamType::VehicleColors => {
            raw_params.get(&param.id).unwrap_or(&param.default)
        }
        _ => raw_params
            .get(&param.id)
            .filter(|v| !v.is_null())
            .unwrap_or(&param.default),
    }
}

/// The picked options in the order the kit lists them.
fn validate_choices(param: &ParamDef, label: &str, input: &Value) -> Result<Value, KitError> {
    let known = |picked: &Value| param.options.iter().any(|option| *picked == *option.id);
    let picked = input
        .as_array()
        .filter(|list| !list.is_empty() && list.iter().all(known))
        .ok_or_else(|| KitError::InvalidChoices {
            label: label.to_string(),
        })?;
    let ids = param.options.iter().map(|option| Value::from(&*option.id));
    Ok(ids.filter(|id| picked.contains(id)).collect())
}

fn validate_color_param(param: &ParamDef, label: &str, input: &Value) -> Result<Value, KitError> {
    let rgba = normalize_color(input, param.alpha).ok_or_else(|| KitError::InvalidColorValue {
        label: label.to_string(),
        value: value_display(input),
    })?;
    Ok(rgba.into_iter().collect())
}

fn validate_number_param(param: &ParamDef, label: &str, input: &Value) -> Result<Value, KitError> {
    let Some(num) = input.as_f64().filter(|n| n.is_finite()) else {
        return Err(KitError::InvalidNumberValue {
            label: label.to_string(),
            value: value_display(input),
        });
    };
    let min = param.min.unwrap_or(f64::NEG_INFINITY);
    let max = param.max.unwrap_or(f64::INFINITY);
    if num < min || num > max {
        return Err(KitError::InvalidNumberValue {
            label: label.to_string(),
            value: value_display(input),
        });
    }
    if is_font_size_key(&param.id) {
        validate_font_size_percent(&param.id, input)?;
    }
    Ok(input.clone())
}

/// Validates font size parameters required when any font base kit is selected (`Tf`).
pub fn validate_selected_font_sizes(
    kits: &[Kit],
    raw_params: &BTreeMap<String, Value>,
) -> Result<Option<(u32, u32)>, KitError> {
    let needs_sizes = kits
        .iter()
        .any(|k| matches!(k.id.as_str(), "base" | "base-gta6" | "base-custom"));
    if !needs_sizes {
        return Ok(None);
    }
    let default_val = Value::from(100);
    let body_raw = raw_params
        .get("bodyFontPercent")
        .filter(|v| !v.is_null())
        .unwrap_or(&default_val);
    let en_raw = raw_params
        .get("enFontPercent")
        .filter(|v| !v.is_null())
        .unwrap_or(&default_val);
    let body = validate_font_size_percent("bodyFontPercent", body_raw)?;
    let en = validate_font_size_percent("enFontPercent", en_raw)?;
    Ok(Some((body, en)))
}

fn substitute_templates_map(
    map: &Map<String, Value>,
    vars: &BTreeMap<String, Value>,
) -> Map<String, Value> {
    map.iter()
        .map(|(k, v)| (k.clone(), substitute_templates_value(v, vars)))
        .collect()
}

fn substitute_templates_value(value: &Value, vars: &BTreeMap<String, Value>) -> Value {
    match value {
        Value::String(s) => match extract_template_param(s).and_then(|id| vars.get(id)) {
            Some(replacement) => replacement.clone(),
            None => Value::String(s.clone()),
        },
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| substitute_templates_value(v, vars))
                .collect(),
        ),
        Value::Object(obj) => Value::Object(substitute_templates_map(obj, vars)),
        other => other.clone(),
    }
}

pub(crate) fn is_font_size_key(key: &str) -> bool {
    matches!(key, "bodyFontPercent" | "enFontPercent")
}

pub(crate) fn json_to_i64(value: &Value) -> Option<i64> {
    if let Some(i) = value.as_i64() {
        return Some(i);
    }
    if let Some(u) = value.as_u64() {
        return i64::try_from(u).ok();
    }
    let f = value.as_f64()?;
    if f.is_finite() && f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
        Some(f as i64)
    } else {
        None
    }
}

fn json_to_u8(value: &Value) -> Option<u8> {
    let i = json_to_i64(value)?;
    u8::try_from(i).ok()
}

fn value_display(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
