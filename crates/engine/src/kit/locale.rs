use std::{collections::BTreeMap, fs, path::Path};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::error::KitError;

/// Supported UI and metadata locales matching Node `locales191`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    ZhCn,
    En,
    Jp,
    Ko,
}

impl Locale {
    pub fn parse(tag: &str) -> Option<Self> {
        match tag {
            "zh_CN" => Some(Self::ZhCn),
            "en" => Some(Self::En),
            "jp" => Some(Self::Jp),
            "ko" => Some(Self::Ko),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh_CN",
            Self::En => "en",
            Self::Jp => "jp",
            Self::Ko => "ko",
        }
    }

    pub fn missing_placeholder(self) -> &'static str {
        match self {
            Self::ZhCn => "暂无翻译",
            Self::En => "Translation unavailable",
            Self::Jp => "翻訳がありません",
            Self::Ko => "번역 없음",
        }
    }

    /// Text in this language, or the author's own wording when it is not translated.
    pub fn pick<'a>(self, get: impl Fn(&str) -> Option<&'a str>) -> &'a str {
        [self, Self::ZhCn, Self::En, Self::Jp, Self::Ko]
            .into_iter()
            .filter_map(|locale| get(locale.as_str()))
            .find(|text| !text.trim().is_empty())
            .unwrap_or(self.missing_placeholder())
    }
}

/// Multi-language text field supporting either a legacy Chinese string or a locale map.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LocalizedText {
    #[default]
    Missing,
    LegacyZh(String),
    Map(BTreeMap<String, String>),
}

impl LocalizedText {
    pub fn from_map(zh_cn: &str, en: &str, jp: &str, ko: &str) -> Self {
        let mut map = BTreeMap::new();
        map.insert("zh_CN".to_string(), zh_cn.to_string());
        map.insert("en".to_string(), en.to_string());
        map.insert("jp".to_string(), jp.to_string());
        map.insert("ko".to_string(), ko.to_string());
        Self::Map(map)
    }

    pub fn from_json_value(
        value: Option<&Value>,
        kit_id: &str,
        field: &'static str,
    ) -> Result<Self, KitError> {
        let Some(value) = value else {
            return Ok(Self::Missing);
        };
        match value {
            Value::Null => Ok(Self::Missing),
            Value::String(s) => Ok(Self::LegacyZh(s.clone())),
            Value::Object(obj) => {
                let mut map = BTreeMap::new();
                for (k, v) in obj {
                    let Some(s) = v.as_str() else {
                        return Err(KitError::InvalidLocalizedField {
                            kit_id: kit_id.to_string(),
                            field,
                        });
                    };
                    map.insert(k.clone(), s.to_string());
                }
                Ok(Self::Map(map))
            }
            _ => Err(KitError::InvalidLocalizedField {
                kit_id: kit_id.to_string(),
                field,
            }),
        }
    }

    /// Supplements a legacy Chinese string using `kit-text.json` (`loc191`).
    /// Only legacy string values are upgraded; explicit locale maps are kept intact.
    pub fn with_kit_text(self, kit_id: &str, slot: usize, table: Option<&KitTextTable>) -> Self {
        let Self::LegacyZh(zh) = self else {
            return self;
        };
        let Some(entry) = table.and_then(|t| t.entries.get(kit_id)) else {
            return Self::LegacyZh(zh);
        };
        Self::from_map(&zh, &entry[slot], &entry[slot + 2], &entry[slot + 4])
    }

    pub fn resolve(&self, locale: Locale) -> &str {
        locale.pick(|tag| match self {
            Self::Missing => None,
            Self::LegacyZh(s) => Some(s.as_str()),
            Self::Map(map) => map.get(tag).map(String::as_str),
        })
    }
}

impl Serialize for LocalizedText {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Missing => serializer.serialize_none(),
            Self::LegacyZh(s) => serializer.serialize_str(s),
            Self::Map(map) => map.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for LocalizedText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_json_value(Some(&value), "<json>", "text").map_err(serde::de::Error::custom)
    }
}

/// Optional tip field in `features.json` where `null`, `false`, or `""` resolves to empty string.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LocalizedTip {
    #[default]
    Empty,
    Text(LocalizedText),
}

impl LocalizedTip {
    pub fn resolve(&self, locale: Locale) -> &str {
        match self {
            Self::Empty => "",
            Self::Text(text) => text.resolve(locale),
        }
    }
}

impl Serialize for LocalizedTip {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Empty => serializer.serialize_str(""),
            Self::Text(text) => text.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for LocalizedTip {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match value {
            Value::Null | Value::Bool(false) => Ok(Self::Empty),
            Value::String(ref s) if s.is_empty() => Ok(Self::Empty),
            other => {
                let text = LocalizedText::from_json_value(Some(&other), "<features>", "tip")
                    .map_err(serde::de::Error::custom)?;
                Ok(Self::Text(text))
            }
        }
    }
}

/// Supplemental translations loaded from `kit-text.json`.
/// Each entry maps kit id to `[en_name, en_desc, jp_name, jp_desc, ko_name, ko_desc]`.
#[derive(Debug, Clone, Default)]
pub struct KitTextTable {
    entries: BTreeMap<String, [String; 6]>,
}

impl KitTextTable {
    pub fn from_json_str(content: &str) -> Result<Self, KitError> {
        let trimmed = content.strip_prefix('\u{feff}').unwrap_or(content);
        let entries: BTreeMap<String, [String; 6]> = serde_json::from_str(trimmed)
            .map_err(|err| KitError::InvalidKitText(err.to_string()))?;
        Ok(Self { entries })
    }

    pub fn from_file(path: &Path) -> Result<Self, KitError> {
        let content = fs::read_to_string(path).map_err(|source| KitError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_json_str(&content)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
