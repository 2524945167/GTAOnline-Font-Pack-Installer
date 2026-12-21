use std::{collections::BTreeMap, fs, path::PathBuf, sync::LazyLock};

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::{Captures, Regex};
use serde::Deserialize;

use crate::support::edit_text;

pub struct Pickups;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct PickupsConfig {
    #[serde(default)]
    /// 要处理的 pickups.meta 游戏路径。
    files: Vec<String>,
    /// 目标条目不存在时使用的 DLC 源文件映射。
    #[serde(default)]
    sources: BTreeMap<String, PathBuf>,
    /// 拾取距离倍率。1 保留每把武器的原版距离。
    #[serde(default = "unscaled")]
    radius: f64,
}

fn unscaled() -> f64 {
    1.0
}

impl Op for Pickups {
    const NAME: &'static str = "pickups";
    const SUMMARY: &'static str = "按设定调整拾取距离和按键拾取行为";
    const EXAMPLE: &'static str = r#"{"files":["update.rpf/common/data/pickups.meta"],"radius":2}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径"];
    const PHASE: Phase = Phase::Pickups;
    type Config = PickupsConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for path in &cfg.files {
            edit_text(cx, path, |content| {
                *content = require_button(content, path, cfg.radius)?;
                Ok(())
            })?;
        }
        for (path, source) in &cfg.sources {
            let raw = fs::read(source).map_err(|err| {
                Error::Invalid(format!("pickups：读取 {} 失败：{err}", source.display()))
            })?;
            let updated = require_button(&text::latin1(&raw), path, cfg.radius)?;
            cx.stage(path, text::encode_latin1(&updated))?;
        }
        Ok(())
    }
}

static ITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<Item type="CPickupData">.*?</PickupFlags>"#)
        .unwrap_or_else(|_| unreachable!())
});
static NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<Name>([^<]+)").unwrap_or_else(|_| unreachable!()));
static RADIUS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(<CollectionRadius(?:FirstPerson)? value=")([^"]*)"#)
        .unwrap_or_else(|_| unreachable!())
});

/// Makes every weapon pickup in `content` need the pickup button and scales its collection radii.
fn require_button(content: &str, path: &str, radius: f64) -> Result<String> {
    let updated = ITEM_RE.replace_all(content, |caps: &Captures<'_>| {
        let block = &caps[0];
        let is_weapon = NAME_RE
            .captures(block)
            .is_some_and(|c| c[1].starts_with("PICKUP_WEAPON_"));
        if !is_weapon || block.contains("RequiresButtonPressToPickup") {
            return block.to_owned();
        }
        let scaled = RADIUS_RE.replace_all(block, |c: &Captures<'_>| match c[2].parse::<f64>() {
            Ok(value) => format!("{}{:.6}", &c[1], value * radius),
            Err(_) => c[0].to_owned(),
        });
        match scaled.strip_suffix("</PickupFlags>") {
            Some(prefix) => format!("{prefix} RequiresButtonPressToPickup</PickupFlags>"),
            None => scaled.into_owned(),
        }
    });
    if updated == content {
        return Err(Error::Invalid(format!("pickups：{path} 中没有可修改项")));
    }
    Ok(updated.into_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::require_button;

    const ITEM: &str = r#"<Item type="CPickupData"><Name>NAME</Name><CollectionRadius value="0.700000"/><CollectionRadiusFirstPerson value="1.000000"/><PickupFlags>CollectableOnFoot ManualPickUp</PickupFlags>"#;

    #[test]
    fn weapons_need_button_and_other_pickups_stay() {
        let text = format!(
            "{}{}",
            ITEM.replace("NAME", "PICKUP_WEAPON_TECPISTOL"),
            ITEM.replace("NAME", "PICKUP_AMMO_PISTOL")
        );
        let out = require_button(&text, "x", 1.5).unwrap();
        let (weapon, ammo) = out.split_at(
            out.find("<Item type=\"CPickupData\"><Name>PICKUP_AMMO")
                .unwrap(),
        );
        assert!(weapon.contains(r#"<CollectionRadius value="1.050000"/>"#));
        assert!(weapon.contains(r#"<CollectionRadiusFirstPerson value="1.500000"/>"#));
        assert!(weapon.ends_with("ManualPickUp RequiresButtonPressToPickup</PickupFlags>"));
        assert_eq!(ammo, ITEM.replace("NAME", "PICKUP_AMMO_PISTOL"));
        assert!(require_button(&out, "x", 1.5).is_err());
        let vanilla = require_button(&text, "x", 1.0).unwrap();
        assert!(vanilla.contains(r#"<CollectionRadius value="0.700000"/>"#));
    }
}
