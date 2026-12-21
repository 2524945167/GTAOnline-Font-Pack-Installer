//! What the installer window shows of kits and `features.json`: localized text, key order kept.

use std::{fmt, fs, io::ErrorKind, path::Path};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{MapAccess, SeqAccess, Visitor},
    ser::SerializeMap,
};
use serde_json::{Map, Number, Value, json};

use super::{
    features::safe_parse_features,
    locale::Locale,
    model::{Kit, ParamType},
};

/// JSON value that keeps object keys in file order. The UI falls back to the first entry of
/// `kitsBy.map`, so the order is part of the contract.
#[derive(Debug, Clone, PartialEq)]
pub enum Ordered {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Ordered>),
    Object(Vec<(String, Ordered)>),
}

impl Ordered {
    fn get(&self, key: &str) -> Option<&Ordered> {
        match self {
            Self::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    /// Plain JSON value; key order is lost.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// `features.json` for the UI (`safeFeatures191`): `(None, None)` when the file is missing,
/// `(None, Some(error))` when it is invalid, otherwise color children get their parameter filled in
/// and every name, desc, label and tip is resolved for `locale`.
pub fn features_for_ui(
    path: &Path,
    kits: &[Kit],
    locale: Locale,
) -> (Option<Ordered>, Option<String>) {
    let content = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return (None, None),
        Err(err) => return (None, Some(format!("features.json: {err}"))),
    };
    if let (None, Some(error)) = safe_parse_features(&content, kits) {
        return (None, Some(error));
    }
    let text = content.strip_prefix('\u{feff}').unwrap_or(&content);
    match serde_json::from_str::<Ordered>(text) {
        Ok(mut raw) => {
            fill_color_params(&mut raw, kits);
            (Some(localize(raw, locale, false)), None)
        }
        Err(err) => (None, Some(format!("features.json: {err}"))),
    }
}

/// Kit parameters as the UI receives them (`kit191`): labels localized, `alpha` only when set.
pub fn params_for_ui(kit: &Kit, locale: Locale) -> Value {
    if kit.params.is_empty() {
        return Value::Null;
    }
    let params = kit.params.iter().map(|p| {
        let mut out = Map::new();
        out.insert("id".into(), p.id.clone().into());
        if p.param_type != ParamType::Color {
            out.insert(
                "type".into(),
                serde_json::to_value(p.param_type).unwrap_or_default(),
            );
        }
        out.insert("label".into(), p.label.resolve(locale).into());
        for (key, value) in [("min", p.min), ("max", p.max), ("step", p.step)] {
            if let Some(number) = value.and_then(Number::from_f64) {
                out.insert(key.into(), js_number(number));
            }
        }
        out.insert("default".into(), p.default.clone());
        let text = [
            ("unit", &p.unit),
            ("catalog", &p.catalog),
            ("appearance", &p.appearance),
        ];
        for (key, value) in text {
            if let Some(value) = value {
                out.insert(key.into(), value.clone().into());
            }
        }
        for (key, set) in [("advanced", p.advanced), ("alpha", p.alpha)] {
            if set {
                out.insert(key.into(), true.into());
            }
        }
        if !p.options.is_empty() {
            let options = p.options.iter();
            out.insert(
                "options".into(),
                options
                    .map(|o| json!({"id": o.id, "label": o.label.resolve(locale)}))
                    .collect(),
            );
        }
        Value::Object(out)
    });
    Value::Array(params.collect())
}

fn js_number(number: Number) -> Value {
    match number.as_f64() {
        Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Value::from(f as i64),
        _ => Value::Number(number),
    }
}

fn fill_color_params(raw: &mut Ordered, kits: &[Kit]) {
    let Ordered::Object(root) = raw else { return };
    for (key, pages) in root.iter_mut() {
        let (true, Ordered::Array(pages)) = (key == "pages", pages) else {
            continue;
        };
        for page in pages {
            let Some(Ordered::Array(items)) = field_mut(page, "items") else {
                continue;
            };
            for item in items
                .iter_mut()
                .filter(|i| i.get("type").and_then(Ordered::str) == Some("colors"))
            {
                let Some(Ordered::Array(children)) = field_mut(item, "children") else {
                    continue;
                };
                children
                    .iter_mut()
                    .for_each(|child| fill_param(child, kits));
            }
        }
    }
}

fn fill_param(child: &mut Ordered, kits: &[Kit]) {
    let first = match child.get("kits") {
        Some(Ordered::Array(ids)) => ids.first().and_then(Ordered::str),
        _ => None,
    };
    let Some(kit) = first.and_then(|id| kits.iter().find(|k| k.id == id)) else {
        return;
    };
    let has_param = child
        .get("param")
        .is_some_and(|p| !matches!(p, Ordered::Null | Ordered::Bool(false)) && p.str() != Some(""));
    if let (false, [only], Ordered::Object(entries)) =
        (has_param, kit.params.as_slice(), &mut *child)
    {
        entries.retain(|(k, _)| k != "param");
        entries.push(("param".into(), Ordered::String(only.id.clone())));
    }
}

fn field_mut<'a>(value: &'a mut Ordered, key: &str) -> Option<&'a mut Ordered> {
    match value {
        Ordered::Object(entries) => entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// `localized191`: text fields resolve to one string, `pages`/`items`/`options`/`children` entries
/// always get a `name`.
fn localize(value: Ordered, locale: Locale, named: bool) -> Ordered {
    match value {
        Ordered::Array(items) => Ordered::Array(
            items
                .into_iter()
                .map(|v| localize(v, locale, named))
                .collect(),
        ),
        Ordered::Object(entries) => {
            let mut out: Vec<(String, Ordered)> = entries
                .into_iter()
                .map(|(key, v)| {
                    let v = match key.as_str() {
                        "tip"
                            if matches!(v, Ordered::Null | Ordered::Bool(false))
                                || v.str() == Some("") =>
                        {
                            Ordered::String(String::new())
                        }
                        "tip" | "name" | "desc" | "label" => text(Some(&v), locale),
                        _ => {
                            let nested =
                                matches!(key.as_str(), "pages" | "items" | "options" | "children");
                            localize(v, locale, nested)
                        }
                    };
                    (key, v)
                })
                .collect();
            if named && !out.iter().any(|(k, _)| k == "name") {
                out.push(("name".into(), text(None, locale)));
            }
            Ordered::Object(out)
        }
        other => other,
    }
}

fn text(value: Option<&Ordered>, locale: Locale) -> Ordered {
    let chosen = locale.pick(|tag| match value {
        Some(object @ Ordered::Object(_)) => object.get(tag).and_then(Ordered::str),
        Some(Ordered::String(s)) => Some(s.as_str()),
        _ => None,
    });
    Ordered::String(chosen.to_owned())
}

impl Serialize for Ordered {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::Number(n) => n.serialize(serializer),
            Self::String(s) => serializer.serialize_str(s),
            Self::Array(items) => items.serialize(serializer),
            Self::Object(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (k, v) in entries {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(OrderedVisitor)
    }
}

struct OrderedVisitor;

impl<'de> Visitor<'de> for OrderedVisitor {
    type Value = Ordered;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<Ordered, E> {
        Ok(Ordered::Null)
    }
    fn visit_none<E>(self) -> Result<Ordered, E> {
        Ok(Ordered::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Ordered, E> {
        Ok(Ordered::Bool(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Ordered, E> {
        Ok(Ordered::Number(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Ordered, E> {
        Ok(Ordered::Number(v.into()))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Ordered, E> {
        Ok(Number::from_f64(v).map_or(Ordered::Null, Ordered::Number))
    }
    fn visit_str<E>(self, v: &str) -> Result<Ordered, E> {
        Ok(Ordered::String(v.to_owned()))
    }
    fn visit_string<E>(self, v: String) -> Result<Ordered, E> {
        Ok(Ordered::String(v))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Ordered, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Ordered::Array(items))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
        let mut entries: Vec<(String, Ordered)> = Vec::new();
        while let Some((key, value)) = map.next_entry::<String, Ordered>()? {
            entries.retain(|(k, _)| *k != key);
            entries.push((key, value));
        }
        Ok(Ordered::Object(entries))
    }
}
