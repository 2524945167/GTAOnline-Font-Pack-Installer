//! Magazines and ammunition for the weapon editor.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use engine::kit::weapon_fields;
use rage::weapons;
use serde_json::{Value, json};

use super::{
    weapons::{CLASSES, VEHICLE},
    write_file,
};
use crate::Result;

pub const CLASS: (&str, [&str; 4]) = (
    "ammo",
    [
        "弹药携带上限",
        "Ammo capacity",
        "弾薬の所持上限",
        "탄약 소지 한도",
    ],
);

/// Last part of the ammunition's id, and what it is called in Chinese, English, Japanese and Korean.
const KINDS: [(&str, [&str; 4]); 7] = [
    ("", ["普通弹", "standard", "通常弾", "일반탄"]),
    ("TRACER", ["曳光弹", "tracer", "曳光弾", "예광탄"]),
    ("INCENDIARY", ["燃烧弹", "incendiary", "焼夷弾", "소이탄"]),
    (
        "ARMORPIERCING",
        ["穿甲弹", "armor piercing", "徹甲弾", "철갑탄"],
    ),
    (
        "FMJ",
        [
            "全金属被甲弹",
            "full metal jacket",
            "フルメタルジャケット弾",
            "풀 메탈 재킷탄",
        ],
    ),
    (
        "HOLLOWPOINT",
        [
            "空尖弹",
            "hollow point",
            "ホローポイント弾",
            "할로 포인트탄",
        ],
    ),
    ("EXPLOSIVE", ["爆炸弹", "explosive", "炸裂弾", "폭발탄"]),
];

/// Capacity of every magazine, by weapon and magazine kind: `WEAPON_PISTOL.02`.
pub fn magazines(tables: &[&str]) -> BTreeMap<String, f64> {
    let mut sizes = BTreeMap::new();
    for content in tables {
        for (name, entry) in weapons::magazines(content) {
            if let Some((gun, kind)) = owner(&name)
                && let Some(size) = number(content, entry, "ClipSize")
            {
                sizes.insert(format!("{gun}.{kind}"), size);
            }
        }
    }
    sizes
}

/// Writes the catalog of the special ammo editor and returns the entries of the weapon editor.
pub fn write(out: &Path, tables: &[&str], known: &BTreeMap<String, Value>) -> Result<Vec<Value>> {
    let ammo = list(tables, known);
    write_special(out, &ammo)?;
    Ok(ammo)
}

/// The ammunition of the weapons people carry; `known` holds the editor's entries of all weapons.
fn list(tables: &[&str], known: &BTreeMap<String, Value>) -> Vec<Value> {
    let users = users(tables, known);
    let mut found = BTreeMap::new();
    for content in tables {
        for (name, entry) in weapons::ammo(content) {
            let limit = number(content, entry, "AmmoMax100MP");
            if let (Some(limit), Some(own)) = (limit, users.get(&name)) {
                let (order, label) = label(&name, own, known);
                let item = describe(&name, &label, limit, own, known);
                found.insert(name, (order, item));
            }
        }
    }
    let mut list: Vec<_> = found.into_values().collect();
    list.sort_by_key(|(order, _)| *order);
    list.into_iter().map(|(_, item)| item).collect()
}

/// The same entries with nothing but their limit.
fn write_special(out: &Path, ammo: &[Value]) -> Result<()> {
    let column = weapon_fields().iter().position(|f| f.id == "AmmoMax");
    let list: Vec<_> = ammo
        .iter()
        .filter(|item| {
            let id = item["id"].as_str().unwrap_or_default();
            let kind = id.rsplit('_').next().unwrap_or_default();
            KINDS[1..].iter().any(|row| row.0 == kind)
        })
        .map(|item| {
            let mut item = item.clone();
            item["values"] = json!([column.map(|i| item["values"][i].clone())]);
            item
        })
        .collect();
    let names = json!({"zh_CN": "特殊子弹", "en": "Special ammo", "jp": "特殊弾", "ko": "특수탄"});
    let catalog = json!({
        "classes": [{"id": CLASS.0, "name": names}],
        "columns": ["AmmoMax"],
        "vehicles": list,
    });
    write_file(out, "special-ammo.json", &serde_json::to_vec(&catalog)?)
}

fn number(content: &str, entry: std::ops::Range<usize>, field: &str) -> Option<f64> {
    weapons::parse(&content[weapons::locate(content, entry, field)?])
}

fn owner(magazine: &str) -> Option<(String, &str)> {
    let (gun, kind) = magazine.strip_prefix("COMPONENT_")?.split_once("_CLIP_")?;
    Some((format!("WEAPON_{gun}"), kind))
}

/// The named weapons people carry that fire each kind of ammunition.
fn users(tables: &[&str], known: &BTreeMap<String, Value>) -> BTreeMap<String, BTreeSet<String>> {
    let carried = |weapon: &str| {
        known
            .get(weapon)
            .is_some_and(|item| item["class"] != VEHICLE.0 && item.get("name").is_some())
    };
    let mut users: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for content in tables {
        for (weapon, entry) in weapons::entries(content) {
            if let Some(at) = weapons::locate(content, entry, "AmmoInfo.ref")
                && carried(&weapon)
            {
                users
                    .entry(content[at].to_owned())
                    .or_default()
                    .insert(weapon);
            }
        }
        for (name, entry) in weapons::magazines(content) {
            if let Some(ammo) = weapons::text(content, entry, "AmmoInfo")
                && let Some((weapon, _)) = owner(&name)
                && carried(&weapon)
            {
                users.entry(ammo.to_owned()).or_default().insert(weapon);
            }
        }
    }
    users
}

/// Where the ammunition goes in the list and its name: that of its weapon class and kind, or that
/// of the weapon it belongs to.
fn label(
    id: &str,
    own: &BTreeSet<String>,
    known: &BTreeMap<String, Value>,
) -> ((usize, usize), Value) {
    let bare = id.trim_start_matches("AMMO_");
    let (family, kind) = bare.split_once('_').unwrap_or((bare, ""));
    let class = CLASSES
        .iter()
        .position(|class| class.0.eq_ignore_ascii_case(family));
    let kind = KINDS.iter().position(|row| row.0 == kind);
    if let (Some(class), Some(kind)) = (class, kind) {
        let name = |i: usize| format!("{} · {}", CLASSES[class].2[i], KINDS[kind].1[i]);
        let names = json!({"zh_CN": name(0), "en": name(1), "jp": name(2), "ko": name(3)});
        return ((class, kind), names);
    }
    let namesake = format!("WEAPON_{bare}");
    let weapon = own.get(&namesake).or_else(|| own.first());
    let name = weapon.map_or(Value::Null, |weapon| known[weapon]["name"].clone());
    ((CLASSES.len(), 0), name)
}

fn describe(
    id: &str,
    name: &Value,
    limit: f64,
    own: &BTreeSet<String>,
    known: &BTreeMap<String, Value>,
) -> Value {
    let values: Vec<_> = weapon_fields()
        .iter()
        .map(|field| (field.id == "AmmoMax").then_some(limit))
        .collect();
    let users: Vec<_> = own
        .iter()
        .map(|weapon| json!({"id": weapon, "name": known[weapon]["name"]}))
        .collect();
    json!({"id": id, "name": name, "class": CLASS.0, "values": values, "models": users})
}
