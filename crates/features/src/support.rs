use engine::ops::{Ctx, Phase, Result};
use indexmap::IndexMap;
use rage::text;
use serde::Deserialize;

pub type Map<T> = IndexMap<String, T>;
pub type Targets<T> = Map<Map<T>>;

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    String(String),
    Number(serde_json::Number),
    Boolean(bool),
    Null,
}

/// A plain type list instead of a derived `anyOf`, so forms show one input rather than a type picker.
impl schemars::JsonSchema for Scalar {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Scalar".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": ["string", "number", "boolean"],
            "description": "要写入的值：文本、数字或 true/false。",
        })
    }
}

impl std::fmt::Display for Scalar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::String(value) => f.write_str(value),
            Self::Number(value) => {
                if let Some(value) = value.as_f64() {
                    f.write_str(&text::format_number(value))
                } else {
                    value.fmt(f)
                }
            }
            Self::Boolean(value) => value.fmt(f),
            Self::Null => f.write_str("null"),
        }
    }
}

pub fn edit_text(
    cx: &mut Ctx<'_, '_>,
    path: &str,
    transform: impl FnOnce(&mut String) -> Result<()>,
) -> Result<()> {
    let mut content = text::latin1(&cx.read(path)?);
    transform(&mut content)?;
    cx.edit(path, text::encode_latin1(&content))
}

pub fn xml_with_fallback<T: Clone + 'static>(
    cx: &mut Ctx<'_, '_>,
    cfg: &Targets<T>,
    phase: Phase,
    transform: fn(&mut String, &Map<T>) -> Result<()>,
) -> Result<()> {
    for (path, rules) in cfg {
        if cx.has_original(path)? {
            edit_text(cx, path, |text| transform(text, rules))?;
        } else {
            let (path, rules) = (path.clone(), rules.clone());
            cx.defer(phase, move |cx| {
                let mut content = text::latin1(&cx.staged_xml(&path)?);
                transform(&mut content, &rules)?;
                cx.edit(&path, text::encode_latin1(&content))
            })?;
        }
    }
    Ok(())
}
