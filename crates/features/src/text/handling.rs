use std::{collections::BTreeSet, ops::Range, path::PathBuf};

use engine::{
    kit::{StatEdit, StatEdits, StatField, handling_fields},
    ops::{Ctx, Error, Op, Phase, Result},
};
use rage::handling;
use serde::Deserialize;

use super::{
    cannon,
    stats::{Tables, changed, splice},
};
use crate::support::Map;

const TABLE: &str = "/common/data/handling.meta";

pub struct Handling;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct HandlingConfig {
    /// 要改的车辆：车辆参数名、参数、倍数或数值。
    vehicles: StatEdits,
    /// 存放 DLC 原版操控表的组件目录，每个文件叫「DLC 包名.meta」。
    #[serde(default)]
    dlc: Option<PathBuf>,
    /// 开关类参数打开时写入的文件：参数、游戏内文件路径、组件文件。
    #[serde(default)]
    switches: Map<Map<PathBuf>>,
}

impl Op for Handling {
    const NAME: &'static str = "handling";
    const SUMMARY: &'static str = "按倍数或固定数值修改指定车辆的操控参数";
    const EXAMPLE: &'static str =
        r#"{"vehicles":{"ADDER":{"fInitialDriveForce":{"mul":1.2},"fSteeringLock":{"set":45}}}}"#;
    const KEYS: &'static [&'static str] = &["车辆参数名，例如 ADDER", "参数，例如 fMass"];
    const PHASE: Phase = Phase::Handling;
    type Config = HandlingConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let tables = Tables {
            op: Self::NAME,
            wanted: |path| path.ends_with(TABLE),
            dlc: cfg.dlc.as_deref(),
            place: |file| (file.trim_end_matches(".meta"), TABLE.to_owned()),
        };
        tables.apply(cx, &cfg.vehicles, rewrite)?;
        if switched_on(&cfg.vehicles, cannon::UNLOCK) {
            cannon::copy(cx)?;
        }
        for (id, files) in &cfg.switches {
            if switched_on(&cfg.vehicles, id) {
                for (path, file) in files {
                    cx.stage_file(path, file)?;
                }
            }
        }
        Ok(())
    }
}

fn switched_on(vehicles: &StatEdits, id: &str) -> bool {
    vehicles
        .values()
        .any(|edits| matches!(edits.get(id), Some(StatEdit::Set(value)) if *value != 0.0))
}

/// Returns the edited table, or `None` when it holds none of the vehicles.
fn rewrite(
    content: &str,
    vehicles: &StatEdits,
    found: &mut BTreeSet<String>,
) -> Result<Option<String>> {
    let mut changes: Vec<(Range<usize>, String)> = Vec::new();
    for (name, entry) in handling::entries(content) {
        let Some(edits) = vehicles.get(&name) else {
            continue;
        };
        if edits.contains_key(cannon::UNLOCK) {
            changes.extend(cannon::remount(content, entry.clone()));
        }
        for (id, edit) in edits {
            let field = field(id)?;
            let places = handling::locate(content, entry.clone(), id);
            if let (true, Some(unset)) = (places.is_empty(), &field.unset) {
                let at = handling::gap(content, entry.clone(), id)
                    .ok_or_else(|| Error::Invalid(format!("handling：{name} 没有地方写 {id}")))?;
                let tag = id.rsplit('.').next().unwrap_or(id);
                let number = changed(field, *edit, &unset.value.to_string()).unwrap_or_default();
                changes.push((at..at, format!("<{tag} value=\"{number}\" />\r\n      ")));
            }
            for range in places {
                let raw = &content[range.clone()];
                let number = changed(field, *edit, raw).ok_or_else(|| {
                    Error::Invalid(format!("handling：{id} 的原值 {raw} 不是数字"))
                })?;
                changes.push((range, number));
            }
        }
        found.insert(name);
    }
    Ok(splice(content, changes))
}

fn field(id: &str) -> Result<&'static StatField> {
    handling_fields()
        .iter()
        .find(|field| field.id == id)
        .ok_or_else(|| Error::Invalid(format!("handling：{id} 不是可以修改的参数")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeSet;

    use engine::kit::StatEdits;

    use super::{rewrite, switched_on};

    #[test]
    fn a_switch_leaves_the_table_alone() {
        let on: StatEdits =
            serde_json::from_str(r#"{"LECTRO":{"skydiveJump":{"set":1}}}"#).unwrap();
        let table = "<handlingName>LECTRO</handlingName>\r\n<fMass value=\"200.0\" />";
        let mut found = BTreeSet::new();
        assert!(rewrite(table, &on, &mut found).unwrap().is_none());
        assert_eq!(found, BTreeSet::from(["LECTRO".to_owned()]));
        assert!(switched_on(&on, "skydiveJump"));
        assert!(!switched_on(&StatEdits::new(), "skydiveJump"));
    }

    #[test]
    fn adds_a_field_the_entry_leaves_out() {
        let table = "<handlingName>VIGILANTE</handlingName>\r\n<fMass value=\"1.0\" />\r\n      <SubHandlingData>";
        let edits: StatEdits = serde_json::from_str(
            r#"{"VIGILANTE":{"fBoostMaxSpeed":{"set":80},"fMass":{"set":2},"fRocketBoostCapacity":{"mul":2}}}"#,
        )
        .unwrap();
        let out = rewrite(table, &edits, &mut BTreeSet::new())
            .unwrap()
            .unwrap();
        assert_eq!(
            out,
            "<handlingName>VIGILANTE</handlingName>\r\n<fMass value=\"2.000000000\" />\r\n      <fBoostMaxSpeed value=\"80.000000000\" />\r\n      <fRocketBoostCapacity value=\"2.500000000\" />\r\n      <SubHandlingData>"
        );
    }

    #[test]
    fn adds_a_sub_item_field() {
        let table = "<handlingName>RUINER2</handlingName>\r\n<SubHandlingData>\r\n<Item type=\"CCarHandlingData\">\r\n</Item>";
        let edits: StatEdits =
            serde_json::from_str(r#"{"RUINER2":{"car.fJumpForceScale":{"mul":2}}}"#).unwrap();
        let out = rewrite(table, &edits, &mut BTreeSet::new())
            .unwrap()
            .unwrap();
        assert!(out.ends_with("\r\n<fJumpForceScale value=\"2.000000000\" />\r\n      </Item>"));
        let tank = table.replace("CCarHandlingData", "CBikeHandlingData");
        assert!(rewrite(&tank, &edits, &mut BTreeSet::new()).is_err());
    }

    #[test]
    fn changes_only_the_chosen_numbers() {
        let table = "<handlingName>ADDER</handlingName>\r\n<fMass value=\"1800.000000\" />\r\n<nInitialDriveGears value=\"7\" />\r\n<handlingName>BATI</handlingName>\r\n<fMass value=\"200.000000\" />";
        let edits: StatEdits = serde_json::from_str(
            r#"{"ADDER":{"fMass":{"mul":0.5},"nInitialDriveGears":{"set":6},"fly.fThrust":{"set":1}},"ZZZ":{"fMass":{"set":1}}}"#,
        )
        .unwrap();
        let mut found = BTreeSet::new();
        let out = rewrite(table, &edits, &mut found).unwrap().unwrap();
        assert_eq!(
            out,
            table
                .replace("1800.000000", "900.000000000")
                .replace("value=\"7\"", "value=\"6\"")
        );
        assert_eq!(found, BTreeSet::from(["ADDER".to_owned()]));
    }
}
