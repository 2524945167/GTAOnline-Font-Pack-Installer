//! Normalizes replies from both sides and lists where they differ.

use serde_json::Value;

/// Keys whose values legitimately differ between runs or by design (`appVersion` vs `recode`).
const IGNORED: [&str; 9] = [
    "t0",
    "ms",
    "appVersion",
    "recode",
    "metadataRevision",
    "checked",
    "time",
    "log",
    "speed",
];

/// Replaces the per-side test directories with placeholders, in both slash styles.
pub fn normalize(value: &Value, dirs: &[(&str, &str)]) -> Value {
    match value {
        Value::String(s) => {
            let mut s = upload_name(s);
            for (dir, placeholder) in dirs {
                s = s
                    .replace(dir, placeholder)
                    .replace(&dir.replace('\\', "/"), placeholder);
            }
            Value::String(s)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| normalize(v, dirs)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(k, _)| !IGNORED.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), normalize(v, dirs)))
                .collect(),
        ),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Value::from(f as i64),
            _ => value.clone(),
        },
        _ => value.clone(),
    }
}

/// Uploaded packages get a random name on each side.
fn upload_name(text: &str) -> String {
    match text.find(".upload-") {
        Some(at) => {
            let end = text[at..].find(".gtakit").map_or(text.len(), |e| at + e);
            format!("{}.upload-*{}", &text[..at], &text[end..])
        }
        None => text.to_owned(),
    }
}

/// Appends one line per differing path. Absent and `null` count as equal, as for the UI.
pub fn diff(node: &Value, rust: &Value, path: &str, out: &mut Vec<String>) {
    match (node, rust) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for key in keys {
                let (x, y) = (
                    a.get(key).unwrap_or(&Value::Null),
                    b.get(key).unwrap_or(&Value::Null),
                );
                diff(x, y, &format!("{path}.{key}"), out);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                diff(x, y, &format!("{path}[{i}]"), out);
            }
        }
        _ if node == rust => {}
        _ => out.push(format!("{path}: node={} rust={}", short(node), short(rust))),
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 160 {
        format!("{}…", text.chars().take(160).collect::<String>())
    } else {
        text
    }
}
