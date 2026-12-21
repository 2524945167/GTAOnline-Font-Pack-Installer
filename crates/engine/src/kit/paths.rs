use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::KitError;

fn resolve_kit_paths_map(map: &Map<String, Value>, dir: &Path) -> Map<String, Value> {
    map.iter()
        .map(|(k, v)| (k.clone(), resolve_kit_paths_value(v, dir)))
        .collect()
}

fn resolve_kit_paths_value(value: &Value, dir: &Path) -> Value {
    match value {
        Value::String(s) => match s.strip_prefix("kit:") {
            Some(rel) => Value::String(join_normalized(dir, rel).to_string_lossy().into_owned()),
            None => Value::String(s.clone()),
        },
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| resolve_kit_paths_value(v, dir))
                .collect(),
        ),
        Value::Object(obj) => Value::Object(resolve_kit_paths_map(obj, dir)),
        other => other.clone(),
    }
}

fn resolve_web_text_paths(dir: &Path, value: &Value) -> Result<Value, KitError> {
    let entries: Vec<&Value> = match value {
        Value::Array(arr) => arr.iter().collect(),
        single => vec![single],
    };
    let mut resolved = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(raw) = entry.as_str().filter(|s| !s.trim().is_empty()) else {
            return Err(KitError::InvalidWebText(dir.display().to_string()));
        };
        let rel = raw.strip_prefix("kit:").unwrap_or(raw);
        let path = if Path::new(rel).is_absolute() {
            PathBuf::from(rel)
        } else {
            join_normalized(dir, rel)
        };
        resolved.push(Value::String(path.to_string_lossy().into_owned()));
    }
    Ok(Value::Array(resolved))
}

fn join_normalized(base: &Path, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for seg in rel.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

fn validate_data_references(value: &Value, dir: &Path) -> Result<(), KitError> {
    match value {
        Value::String(value) => {
            let Some(path) = value.strip_prefix("kit:") else {
                return Ok(());
            };
            let folded = path.replace('\\', "/");
            if folded.starts_with('/')
                || folded
                    .split('/')
                    .any(|part| part == ".." || part.contains(':'))
            {
                return Err(KitError::InvalidDataPath(value.clone()));
            }
            if folded.starts_with("data/") {
                let base = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
                for ancestor in dir
                    .join(&folded)
                    .ancestors()
                    .take_while(|path| *path != dir)
                {
                    if let Ok(actual) = ancestor.canonicalize()
                        && !actual.starts_with(&base)
                    {
                        return Err(KitError::InvalidDataPath(value.clone()));
                    }
                }
            }
        }
        Value::Object(map) => {
            for value in map.values() {
                validate_data_references(value, dir)?;
            }
        }
        Value::Array(items) => {
            for value in items {
                validate_data_references(value, dir)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn resolve_config(
    config: &Map<String, Value>,
    dir: &Path,
) -> Result<Map<String, Value>, KitError> {
    for value in config.values() {
        validate_data_references(value, dir)?;
    }
    let mut resolved = resolve_kit_paths_map(config, dir);
    if let Some(web_text) = config.get("webText") {
        resolved.insert("webText".into(), resolve_web_text_paths(dir, web_text)?);
    }
    Ok(resolved)
}
