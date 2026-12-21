use std::fs;

use serde_json::{Number, Value};

use super::{
    error::KitError,
    model::{Kit, ParamDef, ParamType},
    params::{is_font_size_key, parse_color_str, validate_font_size_percent},
};

/// Parses a single CLI `--set name=value` argument against loaded kits (`E0` / `styleCli191`).
pub fn parse_cli_set_arg(arg: &str, kits: &[Kit]) -> Result<(String, Value), KitError> {
    let Some(eq) = arg.find('=') else {
        return Err(KitError::InvalidCliSetSyntax);
    };
    if eq == 0 {
        return Err(KitError::InvalidCliSetSyntax);
    }
    let key = &arg[..eq];
    let raw_val = &arg[eq + 1..];

    if key == "font_custom" {
        let parsed = parse_json_or_at_file(raw_val, "自定义字体")?;
        return Ok((key.to_string(), parsed));
    }
    if is_font_size_key(key) {
        let num = parse_finite_number(raw_val)
            .ok_or_else(|| KitError::InvalidFontSizePercent(key.to_string()))?;
        let pct = validate_font_size_percent(key, &num)?;
        return Ok((key.to_string(), Value::from(pct)));
    }

    let Some(param) = kits
        .iter()
        .flat_map(|k| k.params.iter())
        .find(|p| p.id == key)
    else {
        let available = kits
            .iter()
            .flat_map(|k| k.params.iter().map(|p| p.id.as_str()))
            .collect::<Vec<_>>()
            .join("、");
        return Err(KitError::UnknownCliParam {
            name: key.to_string(),
            available,
        });
    };

    let value = parse_cli_param_value(param, key, raw_val)?;
    Ok((key.to_string(), value))
}

fn parse_cli_param_value(param: &ParamDef, key: &str, raw_val: &str) -> Result<Value, KitError> {
    match param.param_type {
        ParamType::Switch => match raw_val {
            "true" | "1" => Ok(Value::from(1)),
            "false" | "0" => Ok(Value::from(0)),
            _ => Err(KitError::InvalidSwitchValue {
                label: format!("--set {key}"),
            }),
        },
        ParamType::VehicleStyles => parse_json_or_at_file(raw_val, "车辆外观"),
        ParamType::VehicleHandling | ParamType::WeaponStats | ParamType::AmmoStats => {
            parse_json_or_at_file(raw_val, "参数修改")
        }
        ParamType::VehicleColors => parse_json_or_at_file(raw_val, "自定义颜色"),
        ParamType::Vehicles => {
            let items: Vec<Value> = raw_val
                .split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .map(Value::String)
                .collect();
            Ok(Value::Array(items))
        }
        ParamType::Choices => Ok(raw_val.split(',').map(str::trim).collect()),
        ParamType::Number => parse_cli_number(param, key, raw_val),
        ParamType::Color => {
            let channels = parse_color_str(raw_val).ok_or_else(|| KitError::InvalidCliColor {
                name: key.to_string(),
            })?;
            Ok(Value::Array(
                channels.into_iter().map(Value::from).collect(),
            ))
        }
    }
}

fn parse_cli_number(param: &ParamDef, key: &str, raw_val: &str) -> Result<Value, KitError> {
    let min = param.min.unwrap_or(f64::NEG_INFINITY);
    let max = param.max.unwrap_or(f64::INFINITY);
    let Ok(n) = raw_val.trim().parse::<f64>() else {
        return Err(KitError::CliNumberOutOfRange {
            name: key.to_string(),
            min,
            max,
        });
    };
    if !n.is_finite() || n < min || n > max {
        return Err(KitError::CliNumberOutOfRange {
            name: key.to_string(),
            min,
            max,
        });
    }
    let val = number_to_json(n);
    if is_font_size_key(key) {
        validate_font_size_percent(key, &val)?;
    }
    Ok(val)
}

fn parse_json_or_at_file(raw: &str, kind: &'static str) -> Result<Value, KitError> {
    let content = match raw.strip_prefix('@') {
        Some(path) => fs::read_to_string(path).map_err(|_| KitError::InvalidCliJson { kind })?,
        None => raw.to_string(),
    };
    let text = content.strip_prefix('\u{feff}').unwrap_or(&content);
    serde_json::from_str(text).map_err(|_| KitError::InvalidCliJson { kind })
}

fn parse_finite_number(raw: &str) -> Option<Value> {
    let n = raw.trim().parse::<f64>().ok()?;
    n.is_finite().then(|| number_to_json(n))
}

fn number_to_json(n: f64) -> Value {
    if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
        Value::from(n as i64)
    } else {
        Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}
