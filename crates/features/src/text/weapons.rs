use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::PathBuf,
};

use engine::{
    kit::{StatEdit, StatEdits, weapon_fields},
    ops::{Ctx, Error, Op, Phase, Result},
};
use rage::weapons;
use serde::Deserialize;

use super::stats::{Tables, changed, splice};

/// Field ids of the magazines a weapon can be fitted with besides its default one.
const MAGAZINE: &str = "Magazine.";
/// Story mode and online, each at three levels of the shooting skill.
const AMMO_MAX: [&str; 6] = [
    "AmmoMax",
    "AmmoMax50",
    "AmmoMax100",
    "AmmoMaxMP",
    "AmmoMax50MP",
    "AmmoMax100MP",
];

const FIRE_RATE: &str = "TimeBetweenShots";
/// Playback speed of the firing animations, in the open and from cover.
const FIRE_ANIMATIONS: [&str; 2] = ["AnimFireRateModifier", "AnimBlindFireRateModifier"];
/// Seconds a gun that loads single rounds, such as a missile launcher, also waits between shots.
const RELOADS: [&str; 3] = ["ReloadTimeMP", "ReloadTimeSP", "VehicleReloadTime"];

pub struct Weapons;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct WeaponsConfig {
    /// 要改的武器或弹药：名称、参数、倍数或数值。
    weapons: StatEdits,
    /// 存放 DLC 原版武器表的组件目录，按「DLC 包名/文件名」存放。
    #[serde(default)]
    dlc: Option<PathBuf>,
}

impl Op for Weapons {
    const NAME: &'static str = "weapons";
    const SUMMARY: &'static str = "按倍数或固定数值修改指定武器的参数";
    const EXAMPLE: &'static str =
        r#"{"weapons":{"WEAPON_PISTOL":{"WeaponRange":{"set":200},"ClipSize":{"mul":2}}}}"#;
    const KEYS: &'static [&'static str] = &[
        "武器名或弹药名，例如 WEAPON_PISTOL、AMMO_PISTOL",
        "参数，例如 WeaponRange",
    ];
    const PHASE: Phase = Phase::Weapons;
    type Config = WeaponsConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let tables = Tables {
            op: Self::NAME,
            wanted: |path| path.contains("/common/data/ai/") && path.contains("weapon"),
            dlc: cfg.dlc.as_deref(),
            place: |file| {
                let (pack, name) = file.split_once('/').unwrap_or((file, ""));
                (pack, format!("/common/data/ai/{name}"))
            },
        };
        let mut edits = cfg.weapons.clone();
        let mut gains = BTreeMap::new();
        tables.each(cx, |content| {
            follow_rates(content, &mut edits, &mut gains);
            Ok(None)
        })?;
        tables.apply(cx, &by_item(&edits), rewrite)?;
        if gains.is_empty() {
            return Ok(());
        }
        tables.each(cx, |content| Ok(faster_animations(content, &gains)))
    }
}

/// Moves the edits of special magazines from the weapon to the component the game keeps them in.
fn by_item(edits: &StatEdits) -> StatEdits {
    let mut items = StatEdits::new();
    for (name, own) in edits {
        for (id, edit) in own {
            let (item, tag) = match id.strip_prefix(MAGAZINE) {
                Some(kind) => (magazine(name, kind), "ClipSize"),
                None => (name.clone(), id.as_str()),
            };
            items.entry(item).or_default().insert(tag.into(), *edit);
        }
    }
    items
}

fn magazine(weapon: &str, kind: &str) -> String {
    let gun = weapon.strip_prefix("WEAPON_").unwrap_or(weapon);
    format!("COMPONENT_{gun}_CLIP_{kind}")
}

fn rewrite(
    content: &str,
    edits: &StatEdits,
    found: &mut BTreeSet<String>,
) -> Result<Option<String>> {
    let mut changes = Vec::new();
    let items = [weapons::entries, weapons::magazines, weapons::ammo];
    for (name, entry) in items.iter().flat_map(|list| list(content)) {
        let Some(own) = edits.get(&name) else {
            continue;
        };
        for (id, edit) in own {
            change(content, &entry, id, *edit, &mut changes)
                .ok_or_else(|| Error::Invalid(format!("weapons：{name} 没有 {id} 这一项")))?;
        }
        found.insert(name);
    }
    // The default magazine repeats the capacity of its weapon.
    for (weapon, own) in edits {
        let name = magazine(weapon, "01");
        if let Some(edit) = own.get("ClipSize")
            && let Some((_, entry)) = weapons::magazines(content)
                .into_iter()
                .find(|row| row.0 == name)
        {
            change(content, &entry, "ClipSize", *edit, &mut changes);
        }
    }
    Ok(splice(content, changes))
}

/// Shortens whatever else keeps a weapon from its raised fire rate, unless the user set that too,
/// and notes how many times faster than stock it will fire.
fn follow_rates(content: &str, edits: &mut StatEdits, gains: &mut BTreeMap<String, f64>) {
    let Some(field) = weapon_fields().iter().find(|field| field.id == FIRE_RATE) else {
        return;
    };
    for (name, entry) in weapons::entries(content) {
        let number = |tag: &str| {
            let at = weapons::locate(content, entry.clone(), tag)?;
            weapons::parse(&content[at])
        };
        let Some(own) = edits.get_mut(&name) else {
            continue;
        };
        let (Some(edit), Some(stock)) = (own.get(FIRE_RATE), number(FIRE_RATE)) else {
            continue;
        };
        let interval = field.shown(field.apply(*edit, field.shown(stock)));
        let gain = stock / interval;
        if gain <= 1.0 {
            continue;
        }
        let mut waits = vec!["AlternateWaitTime"];
        if number("ClipSize") == Some(1.0) {
            waits.extend(RELOADS);
            own.entry("AnimReloadRate".into())
                .or_insert(StatEdit::Mul(gain));
        }
        for tag in waits {
            if number(tag).is_some_and(|seconds| seconds > interval) {
                own.entry(tag.into()).or_insert(StatEdit::Set(interval));
            }
        }
        gains.insert(name, gain);
    }
}

/// A gun waits for its firing animation, so a higher rate needs a faster one.
fn faster_animations(content: &str, gains: &BTreeMap<String, f64>) -> Option<String> {
    let mut changes = Vec::new();
    for (name, gain) in gains {
        for (start, _) in content.match_indices(&format!("<Item key=\"{name}\">")) {
            let end = content[start..].find("</Item>")? + start;
            for tag in FIRE_ANIMATIONS {
                let at = weapons::locate(content, start..end, tag);
                if let Some((at, speed)) =
                    at.and_then(|at| Some((at.clone(), weapons::parse(&content[at])?)))
                {
                    changes.push((at, format!("{:.6}", speed * gain)));
                }
            }
        }
    }
    splice(content, changes)
}

fn change(
    content: &str,
    entry: &Range<usize>,
    id: &str,
    edit: StatEdit,
    changes: &mut Vec<(Range<usize>, String)>,
) -> Option<()> {
    let field = weapon_fields().iter().find(|field| field.id == id)?;
    let tags = if id == "AmmoMax" {
        &AMMO_MAX[..]
    } else {
        &[id]
    };
    for tag in tags {
        let at = weapons::locate(content, entry.clone(), tag)?;
        changes.push((at.clone(), changed(field, edit, &content[at])?));
    }
    Some(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{by_item, faster_animations, follow_rates, rewrite};

    #[test]
    fn writes_each_kind_of_value() {
        let table = "<Item type=\"CWeaponInfo\"><Name>GUN</Name><ClipSize value=\"12\" /><TimeBetweenShots value=\"0.040000\" /><Fx><FlashFxLightEnabled value=\"false\" /><FlashFxLightRGBAMin x=\"1.0\" y=\"2.0\" z=\"3.0\" /></Fx></Item>";
        let edits = serde_json::from_str(
            r#"{"GUN":{"ClipSize":{"mul":2.1},"TimeBetweenShots":{"set":3000},"FlashFxLightEnabled":{"set":1},"FlashFxLightRGBAMin.y":{"mul":2}}}"#,
        )
        .unwrap();
        let out = rewrite(table, &edits, &mut BTreeSet::new())
            .unwrap()
            .unwrap();
        let expected = table
            .replace("\"12\"", "\"25\"")
            .replace("0.040000", "0.020000000")
            .replace("false", "true")
            .replace("y=\"2.0\"", "y=\"4.000000000\"");
        assert_eq!(out, expected);
        let bad = serde_json::from_str(r#"{"GUN":{"WeaponRange":{"set":9}}}"#).unwrap();
        assert!(rewrite(table, &bad, &mut BTreeSet::new()).is_err());
    }

    #[test]
    fn firing_animations_keep_up_with_higher_rates() {
        let gun = |name: &str, seconds: &str| {
            format!(
                "<Item type=\"CWeaponInfo\"><Name>{name}</Name><TimeBetweenShots value=\"{seconds}\" /></Item>"
            )
        };
        let table = gun("BOLT", "1.2") + &gun("SLOWER", "0.1") + &gun("WILD", "6.0");
        let mut edits = serde_json::from_str(
            r#"{"BOLT":{"TimeBetweenShots":{"set":150}},"SLOWER":{"TimeBetweenShots":{"mul":0.5}},"WILD":{"TimeBetweenShots":{"set":6000}}}"#,
        )
        .unwrap();
        let mut gains = BTreeMap::new();
        follow_rates(&table, &mut edits, &mut gains);
        let names: Vec<_> = gains.keys().map(String::as_str).collect();
        assert_eq!(names, ["BOLT", "WILD"]);

        let set = |bolt: &str, wild: &str| {
            format!(
                "<Item key=\"BOLT\"><AnimFireRateModifier value=\"{bolt}\" /><AnimBlindFireRateModifier value=\"{bolt}\" /><AnimWantingToShootFireRateModifier value=\"-1.0\" /></Item><Item key=\"SLOWER\"><AnimFireRateModifier value=\"1.0\" /></Item><Item key=\"WILD\"><AnimFireRateModifier value=\"{wild}\" /></Item><Item key=\"BOLT\"><Motion>walk</Motion></Item>"
            )
        };
        let out = faster_animations(&set("1.000000", "0.500000"), &gains).unwrap();
        assert_eq!(out, set("3.000000", "300.000000"));
        assert!(faster_animations(&table, &gains).is_none());
    }

    #[test]
    fn single_round_launchers_reload_within_the_interval() {
        let table = "<Item type=\"CWeaponInfo\"><Name>MISSILE</Name><ClipSize value=\"1\" /><TimeBetweenShots value=\"2.0\" /><ReloadTimeMP value=\"4.0\" /><ReloadTimeSP value=\"-1.0\" /><VehicleReloadTime value=\"4.0\" /><AlternateWaitTime value=\"0.5\" /><AnimReloadRate value=\"1.0\" /></Item>";
        let follow = |table: &str| {
            let mut edits = serde_json::from_str(
                r#"{"MISSILE":{"TimeBetweenShots":{"set":60},"ReloadTimeMP":{"set":3}}}"#,
            )
            .unwrap();
            follow_rates(table, &mut edits, &mut BTreeMap::new());
            serde_json::to_value(&edits["MISSILE"]).unwrap()
        };
        let expected = serde_json::json!({
            "TimeBetweenShots": {"set": 60.0}, "ReloadTimeMP": {"set": 3.0},
            "VehicleReloadTime": {"set": 1.0}, "AnimReloadRate": {"mul": 2.0}
        });
        assert_eq!(follow(table), expected);
        let magazine = follow(&table.replace("ClipSize value=\"1\"", "ClipSize value=\"30\""));
        assert_eq!(magazine.as_object().unwrap().len(), 2);
    }

    #[test]
    fn reaches_magazines_and_ammo() {
        let clip = |name: &str, size: u32| {
            format!(
                "<Item type=\"CWeaponComponentClipInfo\"><Name>COMPONENT_GUN_CLIP_{name}</Name><ClipSize value=\"{size}\" /></Item>"
            )
        };
        let ammo = |low: u32, high: u32| {
            format!(
                "<Item type=\"CAmmoInfo\"><Name>AMMO_GUN</Name><AmmoMax value=\"{low}\" /><AmmoMax50 value=\"{low}\" /><AmmoMax100 value=\"{high}\" /><AmmoMaxMP value=\"{low}\" /><AmmoMax50MP value=\"{low}\" /><AmmoMax100MP value=\"{high}\" /></Item>"
            )
        };
        let table = clip("01", 6) + &clip("02", 8) + &clip("EXPLOSIVE", 4) + &ammo(40, 60);
        let edits = serde_json::from_str(
            r#"{"WEAPON_GUN":{"ClipSize":{"set":7},"Magazine.EXPLOSIVE":{"mul":5}},"AMMO_GUN":{"AmmoMax":{"mul":2}}}"#,
        )
        .unwrap();
        let mut found = BTreeSet::new();
        let out = rewrite(&table, &by_item(&edits), &mut found).unwrap();
        let expected = clip("01", 7) + &clip("02", 8) + &clip("EXPLOSIVE", 20) + &ammo(80, 120);
        assert_eq!(out, Some(expected));
        assert!(found.contains("COMPONENT_GUN_CLIP_EXPLOSIVE") && found.contains("AMMO_GUN"));
    }
}
