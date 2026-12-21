use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    sync::LazyLock,
};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Options, assets::Assets, binary, catalog::Model, hash, names::Names, text};
use crate::{Result, invalid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rules {
    classes: Vec<Class>,
    extra_scene_sets: Vec<String>,
    legacy_selection: LegacySelection,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct LegacySelection {
    models: Vec<String>,
    defaults: Vec<String>,
    explicit_token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Class {
    id: String,
    name: Value,
    dispatch_sets: Vec<String>,
    scene_sets: Vec<String>,
    population_groups: Vec<String>,
    include: Vec<String>,
    exclude: Vec<String>,
}

struct Candidates {
    dispatch: HashMap<String, Vec<String>>,
    scenes: HashMap<String, Vec<String>>,
    population: HashMap<u32, Vec<u32>>,
    model_ids: HashMap<u32, String>,
}

pub fn generate(
    options: &Options<'_>,
    assets: &Assets,
    names: &Names,
    models: &[Model<'_>],
) -> Result<Vec<u8>> {
    let rules: Rules = if let Some(path) = options.dispatch_rules {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        serde_json::from_str(include_str!("../../data/dispatch-rules.json"))?
    };
    let sources = Candidates::read(assets, models)?;
    let descriptions: HashMap<_, _> = models
        .iter()
        .map(|model| (model.id.as_str(), model))
        .collect();
    let mut classes = Vec::new();
    let mut vehicles = Vec::new();
    let mut defaults = Vec::new();
    let mut seen = HashSet::new();
    let mut scene_sets = BTreeSet::new();
    let mut population_groups = Vec::new();
    for class in rules.classes {
        let ids = sources.for_class(&class)?;
        for id in &ids {
            if !seen.insert(id.clone()) {
                return Err(invalid(format!("派遣车型出现在多个类别：{id}")));
            }
            let model = descriptions
                .get(id.as_str())
                .ok_or_else(|| invalid(format!("派遣车型缺少 vehicles.meta 条目：{id}")))?;
            let mut vehicle = model.description(names, model.road());
            vehicle["dispatchClass"] = json!(class.id);
            vehicles.push(vehicle);
        }
        defaults.extend(ids.iter().cloned());
        scene_sets.extend(class.scene_sets.iter().cloned());
        population_groups.extend(class.population_groups.iter().cloned());
        classes.push(
            json!({"id":class.id,"name":class.name,"models":ids,"dispatchSets":class.dispatch_sets,
            "sceneSets":class.scene_sets,"populationGroups":class.population_groups}),
        );
    }
    let scene_sets: Vec<_> = scene_sets
        .into_iter()
        .chain(rules.extra_scene_sets)
        .collect();
    let output = json!({"classes":classes,"vehicles":vehicles,"defaults":defaults,"legacySelection":rules.legacy_selection,
        "sceneSets":scene_sets,"populationGroups":population_groups});
    // Preserve the deployed JSON.stringify(value, null, 2) format and terminal LF.
    let mut bytes = serde_json::to_vec_pretty(&output)?;
    bytes.push(b'\n');
    Ok(bytes)
}

impl Candidates {
    fn read(assets: &Assets, models: &[Model<'_>]) -> Result<Self> {
        static SET: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
            r"(?s)<Vehicle>\s*<Name>([^<]+)</Name>\s*<ConditionalVehicleSets>(.*?)</ConditionalVehicleSets>"
        ).unwrap_or_else(|_|unreachable!())
        });
        static VEHICLE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"<Vehicle>([^<]+)</Vehicle>").unwrap_or_else(|_| unreachable!())
        });
        static SCENE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
            r#"(?s)<Item type="CAmbientModelSet">\s*<Name>([^<]+)</Name>\s*<Models>(.*?)</Models>"#
        ).unwrap_or_else(|_|unreachable!())
        });
        static MODEL: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"<Name>([^<]+)</Name>").unwrap_or_else(|_| unreachable!())
        });
        let dispatch = SET
            .captures_iter(text(assets.vanilla("dispatch.meta")?))
            .map(|m| {
                (
                    m[1].trim().to_owned(),
                    VEHICLE
                        .captures_iter(&m[2])
                        .map(|v| v[1].trim().to_ascii_lowercase())
                        .collect(),
                )
            })
            .collect();
        let scenes = SCENE
            .captures_iter(text(assets.vanilla("vehiclemodelsets.meta")?))
            .map(|m| {
                (
                    m[1].trim().to_ascii_lowercase(),
                    MODEL
                        .captures_iter(&m[2])
                        .map(|v| v[1].trim().to_ascii_lowercase())
                        .collect(),
                )
            })
            .collect();
        let population = binary::population(assets.vanilla("popgroups.ymt")?)?;
        let model_ids = models
            .iter()
            .map(|model| (hash(&model.id), model.id.clone()))
            .collect();
        Ok(Self {
            dispatch,
            scenes,
            population,
            model_ids,
        })
    }

    fn for_class(&self, class: &Class) -> Result<BTreeSet<String>> {
        let mut ids: BTreeSet<_> = class.include.iter().cloned().collect();
        for (keys, map) in [
            (&class.dispatch_sets, &self.dispatch),
            (&class.scene_sets, &self.scenes),
        ] {
            for key in keys {
                let items = map
                    .get(key)
                    .ok_or_else(|| invalid(format!("派遣规则引用了缺失集合：{key}")))?;
                ids.extend(items.iter().cloned());
            }
        }
        for key in &class.population_groups {
            let key_hash = if let Some(hex) = key.strip_prefix("0x") {
                u32::from_str_radix(hex, 16)
                    .map_err(|_| invalid(format!("无效人口组哈希：{key}")))?
            } else {
                hash(key)
            };
            let items = self
                .population
                .get(&key_hash)
                .ok_or_else(|| invalid(format!("派遣规则引用了缺失人口组：{key}")))?;
            for item in items {
                let model = self
                    .model_ids
                    .get(item)
                    .ok_or_else(|| invalid(format!("人口组车型未知：0x{item:08x}")))?;
                ids.insert(model.clone());
            }
        }
        for id in &class.exclude {
            ids.remove(id);
        }
        Ok(ids)
    }
}
