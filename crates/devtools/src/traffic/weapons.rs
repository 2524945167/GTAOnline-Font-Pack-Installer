//! Kit data for the weapon editor: every weapon, the vehicles that mount it, and its stock numbers,
//! then every kind of ammunition with the weapons that fire it.

use std::collections::{BTreeMap, HashMap};

use engine::kit::weapon_fields;
use rage::{handling, text, weapons};
use serde_json::{Value, json};

use super::{
    ammo,
    assets::{Asset, Assets},
    catalog::Model,
    names::{Names, english},
    write_file,
};
use crate::Result;

/// No vehicle mounts it; unlocking the LAZER cannon overwrites it.
const UNUSED: &str = "VEHICLE_WEAPON_PLAYER_HUNTER";

/// Editor class, the weapon groups in it, and its name in Chinese, English, Japanese and Korean.
pub const CLASSES: [(&str, &[&str], [&str; 4]); 10] = [
    (
        "pistol",
        &["GROUP_PISTOL", "GROUP_STUNGUN"],
        ["手枪", "Pistols", "ハンドガン", "권총"],
    ),
    (
        "smg",
        &["GROUP_SMG"],
        ["冲锋枪", "SMGs", "サブマシンガン", "기관단총"],
    ),
    (
        "shotgun",
        &["GROUP_SHOTGUN"],
        ["霰弹枪", "Shotguns", "ショットガン", "산탄총"],
    ),
    (
        "rifle",
        &["GROUP_RIFLE"],
        ["突击步枪", "Assault rifles", "アサルトライフル", "돌격소총"],
    ),
    (
        "mg",
        &["GROUP_MG"],
        ["机枪", "Machine guns", "マシンガン", "기관총"],
    ),
    (
        "sniper",
        &["GROUP_SNIPER"],
        ["狙击枪", "Sniper rifles", "スナイパーライフル", "저격총"],
    ),
    (
        "heavy",
        &["GROUP_HEAVY"],
        ["重型武器", "Heavy weapons", "重火器", "중화기"],
    ),
    (
        "thrown",
        &["GROUP_THROWN"],
        ["投掷物", "Throwables", "投擲武器", "투척 무기"],
    ),
    (
        "melee",
        &["GROUP_MELEE", "GROUP_UNARMED"],
        ["近战", "Melee", "近接武器", "근접 무기"],
    ),
    ("other", &[], ["其他", "Other", "その他", "기타"]),
];
pub const VEHICLE: (&str, [&str; 4]) = (
    "vehicle",
    ["载具武器", "Vehicle weapons", "車両の武器", "차량 무기"],
);

pub fn write(
    out: &std::path::Path,
    assets: &Assets,
    names: &Names,
    models: &[Model<'_>],
) -> Result<()> {
    let tables: Vec<_> = assets
        .newest_last()
        .into_iter()
        .filter(|asset| asset.path.contains("common/data/ai/"))
        .map(|asset| (asset, text::latin1(&asset.data)))
        .filter(|(asset, content)| {
            !weapons::entries(content).is_empty()
                || !weapons::magazines(content).is_empty()
                || asset.path.ends_with("/weaponanimations.meta")
        })
        .collect();
    let users = users(assets, models);
    let texts: Vec<_> = tables.iter().map(|(_, content)| content.as_str()).collect();
    let magazines = ammo::magazines(&texts);
    let mut found = BTreeMap::new();
    for (_, content) in &tables {
        for (name, entry) in weapons::entries(content) {
            if name != UNUSED {
                let item = describe(&name, &content[entry], names, &users, &magazines);
                found.insert(name, item);
            }
        }
    }
    let ammo = ammo::write(out, &texts, &found)?;
    let mut list: Vec<_> = found.into_values().collect();
    let collation = english()?;
    let label = |item: &Value| item["name"]["en"].as_str().unwrap_or("~").to_owned();
    list.sort_by(|a, b| collation.compare(&label(a), &label(b)));
    list.extend(ammo);
    let classes: Vec<_> = std::iter::once(VEHICLE)
        .chain(CLASSES.map(|(id, _, name)| (id, name)))
        .chain([ammo::CLASS])
        .map(|(id, [zh, en, jp, ko])| {
            json!({"id": id, "name": {"zh_CN": zh, "en": en, "jp": jp, "ko": ko}})
        })
        .collect();
    let catalog = json!({
        "classes": classes,
        "columns": weapon_fields().iter().map(|field| &field.id).collect::<Vec<_>>(),
        "vehicles": list,
    });
    write_file(out, "weapons.json", &serde_json::to_vec(&catalog)?)?;
    write_originals(out, &tables)
}

/// The DLC tables update.rpf has no patched copy of.
fn write_originals(out: &std::path::Path, tables: &[(&Asset, String)]) -> Result<()> {
    for (asset, _) in tables {
        if let Some(pack) = asset.pack("/dlcpacks/") {
            let name = asset.path.rsplit('/').next().unwrap_or_default();
            let patched = format!("update/update.rpf/dlc_patch/{pack}/common/data/ai/{name}");
            if tables
                .iter()
                .all(|(other, _)| !other.path.eq_ignore_ascii_case(&patched))
            {
                write_file(out, &format!("weapons/{pack}/{name}"), &asset.data)?;
            }
        }
    }
    Ok(())
}

/// The vehicles that mount each weapon, from their handling entries.
fn users<'a>(assets: &Assets, models: &'a [Model<'a>]) -> HashMap<String, Vec<&'a Model<'a>>> {
    let mut mounted: HashMap<String, Vec<String>> = HashMap::new();
    for asset in assets
        .newest_last()
        .into_iter()
        .filter(|asset| is_handling(asset))
    {
        let content = text::latin1(&asset.data);
        for (name, entry) in handling::entries(&content) {
            let own = content[entry]
                .split('>')
                .filter_map(|part| part.split('<').next())
                .filter(|value| value.contains("WEAPON"))
                .map(str::to_ascii_uppercase)
                .collect();
            mounted.insert(name, own);
        }
    }
    let mut users: HashMap<String, Vec<&Model<'_>>> = HashMap::new();
    for model in models {
        let mut own = mounted.get(&model.handling).cloned().unwrap_or_default();
        own.sort();
        own.dedup();
        for weapon in own {
            users.entry(weapon).or_default().push(model);
        }
    }
    users
}

fn is_handling(asset: &Asset) -> bool {
    asset.path.ends_with("/handling.meta")
}

fn describe(
    id: &str,
    entry: &str,
    names: &Names,
    users: &HashMap<String, Vec<&Model<'_>>>,
    magazines: &BTreeMap<String, f64>,
) -> Value {
    let all = 0..entry.len();
    let group = weapons::text(entry, all.clone(), "Group").unwrap_or_default();
    let class = if id.starts_with("VEHICLE_") || users.contains_key(id) {
        VEHICLE.0
    } else {
        CLASSES
            .iter()
            .find(|(_, groups, _)| groups.contains(&group))
            .map_or("other", |class| class.0)
    };
    let values: Vec<_> = weapon_fields()
        .iter()
        .map(|field| {
            if let Some(kind) = field.id.strip_prefix("Magazine.") {
                return magazines.get(&format!("{id}.{kind}")).copied();
            }
            let at = weapons::locate(entry, all.clone(), &field.id)?;
            let value = field.shown(weapons::parse(&entry[at])?);
            value.is_finite().then_some(value)
        })
        .collect();
    let models: Vec<_> = users
        .get(id)
        .into_iter()
        .flatten()
        .map(|model| json!({"id": model.id, "name": names.label(model.game_name)}))
        .collect();
    let mut item = json!({"id": id, "class": class, "values": values, "models": models});
    let label = weapons::text(entry, all, "HumanNameHash").filter(|key| *key != "WT_INVALID");
    if let Some(name) = label.and_then(|key| names.label(key)) {
        item["name"] = name;
    }
    item
}
