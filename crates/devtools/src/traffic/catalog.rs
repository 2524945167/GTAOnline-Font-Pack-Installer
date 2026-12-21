use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::LazyLock,
};

use regex::Regex;
use serde_json::{Map, Value, json};

use super::{
    assets::{Asset, Assets},
    binary, hash,
    names::{Names, english, object},
    text,
    variations::{Stock, standard_pack},
    write_file,
};
use crate::Result;

pub const CLASSES: [&str; 23] = [
    "compact",
    "sedan",
    "suv",
    "coupe",
    "muscle",
    "sport_classic",
    "sport",
    "super",
    "motorcycle",
    "off_road",
    "industrial",
    "utility",
    "van",
    "cycle",
    "boat",
    "helicopter",
    "plane",
    "service",
    "emergency",
    "military",
    "commercial",
    "rail",
    "open_wheel",
];
const ROAD_GROUPS: [&str; 11] = [
    "VEH_POOR",
    "VEH_MID",
    "VEH_RICH",
    "VEH_HAULAGE",
    "VEH_UTILITY",
    "VEH_FREEWAY",
    "VEH_LARGE_CITY",
    "VEH_COUNTRYSIDE_OFFROAD",
    "VEH_COUNTRYSIDE_ONROAD",
    "VEH_BIKES",
    "VEH_SALT",
];

pub struct Model<'a> {
    pub id: String,
    pub pack: Option<&'a str>,
    pub game_name: &'a str,
    pub class: String,
    pub vehicle_type: &'a str,
    make: &'a str,
    pub handling: String,
    pub flags: &'a str,
    restricted: bool,
    meta_pack: Option<&'a str>,
    asset: &'a Asset,
}

impl Model<'_> {
    pub fn description(&self, names: &Names, include_catalog_fields: bool) -> Value {
        let mut value = json!({"id":self.id,"class":self.class,"gameName":self.game_name,
            "name":names.label(self.game_name).unwrap_or_else(||object(|_|json!(self.id)))});
        if include_catalog_fields {
            if let Some(make) = names.label(self.make) {
                value["make"] = make;
            }
            if let Some(pack) = self.pack {
                value["pack"] = json!(pack);
            }
        }
        value
    }

    fn error(&self, stock: &Stock<'_>) -> Option<&'static str> {
        if stock.counts.get(&self.id).copied().unwrap_or_default() == 0 {
            Some("no_carvariations")
        } else if self.restricted
            && self.meta_pack.is_none()
            && !self.asset.path.contains("update.rpf/")
        {
            Some("unpatchable_meta")
        } else {
            None
        }
    }

    pub fn road(&self) -> bool {
        const LAND: [&str; 7] = [
            "CAR",
            "BIKE",
            "QUADBIKE",
            "BICYCLE",
            "AMPHIBIOUS_AUTOMOBILE",
            "AMPHIBIOUS_QUADBIKE",
            "SUBMARINECAR",
        ];
        LAND.contains(&self.vehicle_type)
            && CLASSES.contains(&self.class.as_str())
            && self.class != "rail"
            && !["cutter", "minitank", "rcbandito"].contains(&self.id.as_str())
    }
}

pub fn models(assets: &Assets) -> Vec<Model<'_>> {
    let mut rows = Vec::<Model<'_>>::new();
    let mut index = BTreeMap::<String, usize>::new();
    for asset in assets.ranked("vehicles.meta") {
        let pack = asset.pack("update/x64/dlcpacks/");
        let meta_pack = standard_pack(
            asset,
            "/dlcpacks/",
            "dlc.rpf/common/data/levels/gta5/vehicles.meta",
        );
        let body = tag(text(&asset.data), "InitDatas");
        for item in body.split("<modelName>").skip(1) {
            let id = item
                .split_once("</modelName>")
                .map_or("", |(id, _)| id)
                .trim()
                .to_ascii_lowercase();
            if id.is_empty() {
                continue;
            }
            let mut model = model_row(&id, item, asset, pack, meta_pack);
            if let Some(&i) = index.get(&id) {
                model.pack = rows[i].pack;
                rows[i] = model;
            } else {
                index.insert(id, rows.len());
                rows.push(model);
            }
        }
    }
    rows
}

fn model_row<'a>(
    id: &str,
    item: &'a str,
    asset: &'a Asset,
    pack: Option<&'a str>,
    meta_pack: Option<&'a str>,
) -> Model<'a> {
    let class = tag(item, "vehicleClass")
        .trim_start_matches("VC_")
        .to_ascii_lowercase();
    let flags = tag(item, "flags");
    Model {
        id: id.into(),
        pack,
        meta_pack,
        asset,
        game_name: tag(item, "gameName"),
        make: tag(item, "vehicleMakeName"),
        class: if class == "compacts" {
            "compact".into()
        } else {
            class
        },
        vehicle_type: tag(item, "type").trim_start_matches("VEHICLE_TYPE_"),
        handling: tag(item, "handlingId").to_ascii_uppercase(),
        flags,
        restricted: tag(item, "swankness") == "SWANKNESS_5"
            || flags
                .split_whitespace()
                .any(|flag| matches!(flag, "FLAG_DONT_SPAWN_AS_AMBIENT" | "FLAG_SMALL_WORKER")),
    }
}

fn tag<'a>(item: &'a str, name: &str) -> &'a str {
    item.split_once(&format!("<{name}>"))
        .and_then(|(_, tail)| tail.split_once(&format!("</{name}>")))
        .map_or("", |(value, _)| value.trim())
}

pub struct Catalog<'a> {
    pub vehicles: Vec<Value>,
    classes: Vec<Value>,
    defaults: Vec<String>,
    routes: Map<String, Value>,
    copies: BTreeMap<&'a str, &'a Asset>,
    big: Vec<String>,
}

pub fn build<'a>(
    assets: &Assets,
    names: &Names,
    models: &'a [Model<'a>],
    stock: &Stock<'_>,
) -> Result<Catalog<'a>> {
    let selected = models
        .iter()
        .filter(|model| model.road())
        .collect::<Vec<_>>();
    let vehicles = ordered_catalog(names, &Names::catalog_order(assets)?, &selected, stock)?;
    let groups = binary::population(assets.vanilla("popgroups.ymt")?)?;
    let defaults: HashSet<_> = ROAD_GROUPS
        .iter()
        .filter_map(|group| groups.get(&hash(group)))
        .flatten()
        .copied()
        .collect();
    let defaults = vehicles
        .iter()
        .filter_map(|v| v["id"].as_str())
        .filter(|id| defaults.contains(&hash(id)))
        .map(str::to_owned)
        .collect();
    let classes = CLASSES
        .iter()
        .enumerate()
        .filter(|(_, c)| selected.iter().any(|model| &model.class == *c))
        .map(|(i, c)| json!({"id":c,"name":names.label(&format!("VEH_CLASS_{i}"))}))
        .collect();
    let (mut routes, mut copies) = (Map::new(), BTreeMap::new());
    for model in &selected {
        if let Some(pack) = model.meta_pack {
            routes.insert(model.id.clone(), json!(pack));
            copies.insert(pack, model.asset);
        }
    }
    let big = big_handling(assets);
    let mut big = selected
        .iter()
        .filter(|model| big.contains(&model.handling))
        .map(|model| model.id.clone())
        .collect::<Vec<_>>();
    big.sort();
    Ok(Catalog {
        vehicles,
        classes,
        defaults,
        routes,
        copies,
        big,
    })
}

fn ordered_catalog(
    names: &Names,
    order: &Names,
    selected: &[&Model<'_>],
    stock: &Stock<'_>,
) -> Result<Vec<Value>> {
    // The deployed catalog kept its original order when display labels were updated.
    let mut ordered = selected
        .iter()
        .map(|model| {
            let class = CLASSES.iter().position(|&class| model.class == class);
            let label = order
                .english_label(model.game_name)
                .unwrap_or_else(|| model.id.clone());
            (class, label, model)
        })
        .collect::<Vec<_>>();
    let collation = english()?;
    ordered.sort_by(|(a_class, a_name, a), (b_class, b_name, b)| {
        a_class
            .cmp(b_class)
            .then_with(|| collation.compare(a_name, b_name))
            .then_with(|| collation.compare(&a.id, &b.id))
    });
    Ok(ordered
        .into_iter()
        .map(|(_, _, model)| {
            let mut desc = model.description(names, true);
            if let Some(reason) = model.error(stock) {
                desc["ambient"] = json!({"ok":false,"reason":reason});
            }
            desc
        })
        .collect())
}

fn big_handling(assets: &Assets) -> HashSet<String> {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)<handlingName>\s*([^<\s]+)\s*</handlingName>(.*?)</Item>")
            .unwrap_or_else(|_| unreachable!())
    });
    let mut big = HashSet::new();
    let mut files: Vec<_> = assets.named("handling.meta").collect();
    files.sort_by_key(|asset| {
        if asset.path.starts_with("update/update.rpf/") {
            3
        } else if asset.path.starts_with("x64w.rpf/") {
            2
        } else {
            u8::from(asset.path.starts_with("update/x64/dlcpacks/"))
        }
    });
    for asset in files {
        for row in ROW.captures_iter(text(&asset.data)) {
            if let Ok(flags) = u32::from_str_radix(tag(&row[2], "strModelFlags"), 16) {
                let key = row[1].to_ascii_uppercase();
                if flags & 8 != 0 {
                    big.insert(key);
                } else {
                    big.remove(&key);
                }
            }
        }
    }
    big
}

impl Catalog<'_> {
    pub fn write(&self, out: &Path) -> Result<()> {
        let reasons: Value = serde_json::from_str(include_str!("../../data/traffic-reasons.json"))?;
        let catalog = json!({"classes":self.classes,"reasons":reasons,"vehicles":self.vehicles,"defaults":self.defaults});
        let sources = json!({"packs":self.copies.keys().collect::<Vec<_>>(),"routes":self.routes,"big":self.big});
        // Both catalog JSON files use compact JSON.stringify output.
        write_file(out, "vehicles.json", &serde_json::to_vec(&catalog)?)?;
        write_file(out, "vehicles-sources.json", &serde_json::to_vec(&sources)?)?;
        for (pack, asset) in &self.copies {
            write_file(out, &format!("vehicles/{pack}/vehicles.meta"), &asset.data)?;
        }
        Ok(())
    }
}
