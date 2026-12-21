use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::locale::{Locale, LocalizedText};

/// Installer compatibility version matching Node `qn`.
pub const INSTALLER_COMPAT_VERSION: &str = "1.9.1";

pub use crate::ops::ALLOWED_OPS;

/// Supported parametric config generators; implementations live in the features layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GeneratorKind {
    Traffic,
    TrafficCars,
    Explosion,
    NightBoost,
}

impl GeneratorKind {
    pub const ALL: [Self; 4] = [
        Self::Traffic,
        Self::TrafficCars,
        Self::Explosion,
        Self::NightBoost,
    ];
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "traffic" => Some(Self::Traffic),
            "trafficCars" => Some(Self::TrafficCars),
            "explosion" => Some(Self::Explosion),
            "nightBoost" => Some(Self::NightBoost),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Traffic => "traffic",
            Self::TrafficCars => "trafficCars",
            Self::Explosion => "explosion",
            Self::NightBoost => "nightBoost",
        }
    }
}

/// Parameter value kind declared in `kit.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ParamType {
    #[default]
    #[serde(rename = "color")]
    Color,
    #[serde(rename = "number")]
    Number,
    #[serde(rename = "switch")]
    Switch,
    #[serde(rename = "vehicles")]
    Vehicles,
    #[serde(rename = "vehicleStyles")]
    VehicleStyles,
    #[serde(rename = "vehicleColors")]
    VehicleColors,
    #[serde(rename = "vehicleHandling")]
    VehicleHandling,
    /// Numbers of weapons.
    #[serde(rename = "weaponStats")]
    WeaponStats,
    /// How much of each special ammo can be carried.
    #[serde(rename = "ammoStats")]
    AmmoStats,
    /// Any of the kit's own `options`, at least one.
    #[serde(rename = "choices")]
    Choices,
}

/// One answer of a `choices` parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamOption {
    pub id: String,
    pub label: LocalizedText,
}

/// Parameter metadata declared on a kit.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamDef {
    pub id: String,
    pub label: LocalizedText,
    pub param_type: ParamType,
    pub default: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub unit: Option<String>,
    pub advanced: bool,
    pub alpha: bool,
    pub catalog: Option<String>,
    pub appearance: Option<String>,
    pub options: Vec<ParamOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub page: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(rename = "as", default)]
    pub kind: PlacementKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlacementKind {
    #[default]
    Switch,
    Option,
}

impl Placement {
    pub fn problem(&self, features: Option<&super::Features>) -> Option<String> {
        let page =
            features.and_then(|layout| layout.pages.iter().find(|page| page.id == self.page));
        match (page, &self.item) {
            (None, _) => Some(format!("组件位置的页面不存在：{}", self.page)),
            (Some(page), Some(id))
                if !page.items.iter().any(|item| {
                    &item.id == id
                        || item.options.iter().any(|opt| &opt.id == id)
                        || item.children.iter().any(|child| &child.id == id)
                }) =>
            {
                Some(format!("组件位置的选项不存在：{}/{id}", self.page))
            }
            _ => None,
        }
    }
}

/// Parsed and normalized kit metadata plus raw JSON config.
#[derive(Debug, Clone, PartialEq)]
pub struct Kit {
    pub id: String,
    pub name: LocalizedText,
    pub desc: LocalizedText,
    pub version: u64,
    pub min_installer: String,
    pub group: Option<String>,
    pub order: f64,
    pub required: bool,
    pub external: bool,
    pub online: bool,
    pub format: u64,
    pub auto_install: bool,
    pub placement: Option<Placement>,
    pub tags: Vec<String>,
    pub night_baseline: bool,
    /// Import time in ms from `.imported`; 0 for built-in kits. The higher one wins a write both kits make.
    pub priority: u64,
    pub exclusive: Option<String>,
    pub conflicts: Vec<String>,
    pub default: bool,
    pub game: Option<String>,
    pub generator: Option<String>,
    pub params: Vec<ParamDef>,
    pub config: Map<String, Value>,
    pub parent: Option<String>,
    pub section: Option<String>,
    pub replaces: Vec<String>,
    pub patch: bool,
    pub dir: PathBuf,
    pub problem: Option<String>,
}

impl Kit {
    pub fn resolve_name(&self, locale: Locale) -> &str {
        self.name.resolve(locale)
    }

    pub fn resolve_desc(&self, locale: Locale) -> &str {
        self.desc.resolve(locale)
    }

    pub fn generator_kind(&self) -> Option<GeneratorKind> {
        self.generator.as_deref().and_then(GeneratorKind::parse)
    }

    /// Matches Node `Ce`: empty shell kit has no config, params, or generator (except `base-custom`).
    pub fn is_shell(&self) -> bool {
        self.id != "base-custom"
            && self.config.is_empty()
            && self.params.is_empty()
            && self.generator.is_none()
    }
}

pub fn is_valid_kit_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Compares two dot-separated 3-component versions (`p0` in Node): returns true iff `min > current`.
pub fn version_exceeds(min: &str, current: &str) -> bool {
    parse_semver3(min) > parse_semver3(current)
}

fn parse_semver3(version: &str) -> [u64; 3] {
    let mut parts = [0u64; 3];
    for (slot, seg) in parts.iter_mut().zip(version.split('.')) {
        *slot = seg.trim().parse::<u64>().unwrap_or(0);
    }
    parts
}

/// Checks installer compatibility and config operation whitelist (`rn` in Node).
pub fn check_compatibility(
    min_installer: &str,
    config: &Map<String, Value>,
    generator: Option<&str>,
) -> Option<String> {
    if version_exceeds(min_installer, INSTALLER_COMPAT_VERSION) {
        return Some(format!("需要安装器 v{min_installer} 或更新版本"));
    }
    let mut unsupported: Vec<&str> = config
        .keys()
        .map(String::as_str)
        .filter(|key| !ALLOWED_OPS.contains(key))
        .collect();
    if let Some(gen_name) = generator
        && GeneratorKind::parse(gen_name).is_none()
    {
        unsupported.push(gen_name);
    }
    if !unsupported.is_empty() {
        return Some(format!(
            "用到了本安装器不支持的功能（{}），请更新安装器",
            unsupported.join("、")
        ));
    }
    None
}

#[cfg(test)]
mod metadata_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn workshop_metadata_defaults_and_checks_locations_separately() {
        let parse = |raw| crate::kit::parse_kit_json(raw, PathBuf::new(), None).unwrap();
        let legacy = parse(serde_json::json!({"id":"legacy", "config":{}}));
        assert_eq!(legacy.format, 1);
        assert!(!legacy.auto_install && legacy.placement.is_none() && legacy.tags.is_empty());

        let new = parse(serde_json::json!({
            "id":"new", "format":1, "autoInstall":true, "tags":["online"],
            "placement":{"page":"graphics","item":"style","as":"option"},
            "config":{}
        }));
        assert!(new.auto_install && new.problem.is_none());
        assert_eq!(new.tags, ["online"]);
        assert!(new.placement.unwrap().problem(None).is_some());
    }
}
