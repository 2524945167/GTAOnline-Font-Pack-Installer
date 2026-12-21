use std::{collections::BTreeSet, fmt, fs, io::ErrorKind, path::Path};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, MapAccess, Visitor},
    ser::SerializeMap,
};

use super::{
    error::KitError,
    locale::{LocalizedText, LocalizedTip},
    model::Kit,
};

/// Top-level `features.json` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Features {
    pub version: u32,
    #[serde(default)]
    pub pages: Vec<FeaturePage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeaturePage {
    pub id: String,
    #[serde(default)]
    pub name: LocalizedText,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub items: Vec<FeatureItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeatureItemType {
    Switch,
    Choice,
    Colors,
    Group,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureItem {
    pub id: String,
    #[serde(default)]
    pub name: LocalizedText,
    #[serde(rename = "type")]
    pub item_type: FeatureItemType,
    #[serde(default)]
    pub tip: Option<LocalizedTip>,
    #[serde(default)]
    pub kits: Vec<String>,
    #[serde(rename = "kitsBy", default)]
    pub kits_by: Option<KitsBy>,
    #[serde(default)]
    pub options: Vec<FeatureOption>,
    #[serde(default)]
    pub children: Vec<FeatureChild>,
    #[serde(default)]
    pub panel: Option<String>,
    #[serde(default)]
    pub hide: Vec<ConditionExpr>,
    #[serde(default)]
    pub show: Vec<ConditionExpr>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureOption {
    pub id: String,
    #[serde(default)]
    pub name: LocalizedText,
    #[serde(default)]
    pub kits: Vec<String>,
    #[serde(rename = "kitsBy", default)]
    pub kits_by: Option<KitsBy>,
    #[serde(rename = "requiresKits", default)]
    pub requires_kits: Vec<String>,
    #[serde(default)]
    pub tip: Option<LocalizedTip>,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub panel: Option<String>,
    #[serde(default)]
    pub hide: Vec<ConditionExpr>,
    #[serde(default)]
    pub show: Vec<ConditionExpr>,
    #[serde(default)]
    pub lock: Vec<ConditionExpr>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureChild {
    pub id: String,
    #[serde(default)]
    pub name: LocalizedText,
    #[serde(default)]
    pub kits: Vec<String>,
    #[serde(default)]
    pub param: Option<String>,
    #[serde(default)]
    pub tip: Option<LocalizedTip>,
    #[serde(default)]
    pub hide: Vec<ConditionExpr>,
    #[serde(default)]
    pub show: Vec<ConditionExpr>,
}

/// Conditional kit lookup table (`kitsBy: { of, map }`), preserving JSON key order so the fallback
/// to the first entry matches JS `Object.values(map)[0]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitsBy {
    pub of: String,
    #[serde(
        deserialize_with = "deserialize_ordered_map",
        serialize_with = "serialize_ordered_map"
    )]
    pub map: Vec<(String, Vec<String>)>,
}

impl KitsBy {
    /// Resolves kits for `selected_value`, falling back to the first entry when unmatched.
    pub fn resolve(&self, selected_value: Option<&str>) -> &[String] {
        if let Some(val) = selected_value
            && let Some((_, kits)) = self.map.iter().find(|(k, _)| k == val)
        {
            return kits;
        }
        self.map.first().map_or(&[], |(_, kits)| kits.as_slice())
    }
}

/// Condition expression of the form `item_id=value` used by `hide`, `show`, and `lock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionExpr {
    pub item_id: String,
    pub expected: String,
}

impl ConditionExpr {
    pub fn parse(raw: &str) -> Result<Self, KitError> {
        let Some(eq) = raw.find('=') else {
            return Err(KitError::InvalidConditionExpr(raw.to_string()));
        };
        if eq == 0 {
            return Err(KitError::InvalidConditionExpr(raw.to_string()));
        }
        Ok(Self {
            item_id: raw[..eq].to_string(),
            expected: raw[eq + 1..].to_string(),
        })
    }

    pub fn eval<'a>(&self, lookup: impl Fn(&str) -> Option<&'a str>) -> bool {
        lookup(&self.item_id) == Some(self.expected.as_str())
    }
}

impl Serialize for ConditionExpr {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{}={}", self.item_id, self.expected))
    }
}

impl<'de> Deserialize<'de> for ConditionExpr {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(de::Error::custom)
    }
}

/// Evaluates `show`/`hide` rules matching UI `hidden(it)`:
/// hidden if any `show` condition fails or any `hide` condition holds.
pub fn is_hidden<'a>(
    show: &[ConditionExpr],
    hide: &[ConditionExpr],
    lookup: impl Fn(&str) -> Option<&'a str>,
) -> bool {
    let show_failed = !show.is_empty() && !show.iter().all(|c| c.eval(&lookup));
    let hide_matched = hide.iter().any(|c| c.eval(&lookup));
    show_failed || hide_matched
}

/// Evaluates `lock` rules matching UI `locked(o)`: locked if any condition holds.
pub fn is_locked<'a>(lock: &[ConditionExpr], lookup: impl Fn(&str) -> Option<&'a str>) -> bool {
    lock.iter().any(|c| c.eval(&lookup))
}

/// Checks whether all required kits of an option exist in the kit registry (`requiresKits`).
pub fn option_kits_present(
    option: &FeatureOption,
    selected_of: Option<&str>,
    kits: &[Kit],
) -> bool {
    let effective = match &option.kits_by {
        Some(kb) => kb.resolve(selected_of),
        None => option.kits.as_slice(),
    };
    let has = |id: &str| kits.iter().any(|k| k.id == id);
    effective.iter().all(|id| has(id)) && option.requires_kits.iter().all(|id| has(id))
}

/// Parses and validates `features.json` text against `kits` (`features191`).
pub fn parse_features_str(content: &str, kits: &[Kit]) -> Result<Features, KitError> {
    let trimmed = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut features: Features =
        serde_json::from_str(trimmed).map_err(|source| KitError::Json {
            path: Path::new("features.json").to_path_buf(),
            source,
        })?;
    validate_features(&mut features, kits)?;
    Ok(features)
}

/// Validates page/item/color ids and resolves single-parameter color references (`features191`).
pub fn validate_features(features: &mut Features, kits: &[Kit]) -> Result<(), KitError> {
    let mut page_ids = BTreeSet::new();
    let mut item_ids = BTreeSet::new();

    for page in &mut features.pages {
        if !page_ids.insert(page.id.clone()) {
            return Err(KitError::DuplicateFeaturePage(page.id.clone()));
        }
        for item in &mut page.items {
            if !item_ids.insert(item.id.clone()) {
                return Err(KitError::DuplicateFeatureItem(item.id.clone()));
            }
            if item.item_type == FeatureItemType::Colors {
                validate_color_children(&mut item.children, &mut item_ids, kits)?;
            }
        }
    }
    Ok(())
}

fn validate_color_children(
    children: &mut [FeatureChild],
    item_ids: &mut BTreeSet<String>,
    kits: &[Kit],
) -> Result<(), KitError> {
    for child in children {
        if !item_ids.insert(child.id.clone()) {
            return Err(KitError::DuplicateColorItem(child.id.clone()));
        }
        let Some(kit_id) = child.kits.first() else {
            continue;
        };
        let Some(kit) = kits.iter().find(|k| k.id == *kit_id) else {
            continue;
        };
        if child.param.is_none() && kit.params.len() == 1 {
            child.param = Some(kit.params[0].id.clone());
        }
        let matched = child
            .param
            .as_deref()
            .is_some_and(|p| kit.params.iter().any(|kp| kp.id == p));
        if !matched {
            return Err(KitError::ColorParamMismatch {
                item_id: child.id.clone(),
                param: child
                    .param
                    .clone()
                    .unwrap_or_else(|| "undefined".to_string()),
            });
        }
    }
    Ok(())
}

/// Safe loader matching Node `safeFeatures191` + `ue`:
/// missing file returns `(None, None)`; parse or validation errors return `(None, Some("features.json: ..."))`.
pub fn safe_load_features(path: &Path, kits: &[Kit]) -> (Option<Features>, Option<String>) {
    let content = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return (None, None),
        Err(err) => return (None, Some(format!("features.json: {err}"))),
    };
    safe_parse_features(&content, kits)
}

/// Safe parser returning `(Option<Features>, Option<String>)` with `features.json: ` error prefix.
pub fn safe_parse_features(content: &str, kits: &[Kit]) -> (Option<Features>, Option<String>) {
    match parse_features_str(content, kits) {
        Ok(features) => (Some(features), None),
        Err(err) => (None, Some(format!("features.json: {err}"))),
    }
}

fn deserialize_ordered_map<'de, D>(deserializer: D) -> Result<Vec<(String, Vec<String>)>, D::Error>
where
    D: Deserializer<'de>,
{
    struct OrderedMapVisitor;

    impl<'de> Visitor<'de> for OrderedMapVisitor {
        type Value = Vec<(String, Vec<String>)>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a JSON object mapping option values to kit id arrays")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut access: M) -> Result<Self::Value, M::Error> {
            let mut entries = Vec::new();
            while let Some((key, value)) = access.next_entry::<String, Vec<String>>()? {
                entries.push((key, value));
            }
            Ok(entries)
        }
    }

    deserializer.deserialize_map(OrderedMapVisitor)
}

fn serialize_ordered_map<S>(
    entries: &[(String, Vec<String>)],
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let mut map = serializer.serialize_map(Some(entries.len()))?;
    for (k, v) in entries {
        map.serialize_entry(k, v)?;
    }
    map.end()
}
