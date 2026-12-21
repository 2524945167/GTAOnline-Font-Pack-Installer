//! The numbers the vehicle and weapon editors may change, and validation of their edits.

use std::{collections::BTreeMap, sync::LazyLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{error::KitError, model::ParamType};

/// Field names, groups and limits; also handed to the window as is.
const HANDLING_FIELDS: &str = include_str!("../../data/handling-fields.json");
const WEAPON_FIELDS: &str = include_str!("../../data/weapon-fields.json");
/// The one number of the special ammo editor, which needs no token; everything else a weapon has
/// stays out of its reach.
const AMMO_FIELDS: &str = include_str!("../../data/ammo-fields.json");
const MAX_FACTOR: f64 = 10.0;

/// One changeable number of a vehicle's `handling.meta` entry or of a weapon.
#[derive(Debug, Deserialize)]
pub struct StatField {
    pub id: String,
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub whole: bool,
    /// Shown per minute; the file stores the seconds each one takes.
    #[serde(default, rename = "perMinute")]
    per_minute: bool,
    /// Vehicle kinds the game reads this number for; empty means every vehicle that has it.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// Handling names offering this switch. It is no `handling.meta` number.
    #[serde(default)]
    pub only: Vec<String>,
    /// Number the game uses when a vehicle's entry leaves the tag out.
    pub unset: Option<UnsetValue>,
}

#[derive(Debug, Deserialize)]
pub struct UnsetValue {
    /// A vehicle uses this number when it has one of these `vehicles.meta` flags.
    pub flags: Vec<String>,
    pub value: f64,
}

fn read_fields(table: &str) -> Vec<StatField> {
    #[derive(Deserialize)]
    struct Table {
        fields: Vec<StatField>,
    }
    serde_json::from_str::<Table>(table)
        .unwrap_or_else(|_| unreachable!())
        .fields
}

pub fn handling_fields() -> &'static [StatField] {
    static FIELDS: LazyLock<Vec<StatField>> = LazyLock::new(|| read_fields(HANDLING_FIELDS));
    &FIELDS
}

pub fn weapon_fields() -> &'static [StatField] {
    static FIELDS: LazyLock<Vec<StatField>> = LazyLock::new(|| read_fields(WEAPON_FIELDS));
    &FIELDS
}

fn ammo_fields() -> &'static [StatField] {
    static FIELDS: LazyLock<Vec<StatField>> = LazyLock::new(|| read_fields(AMMO_FIELDS));
    &FIELDS
}

impl ParamType {
    /// The field table behind an editor parameter, as JSON and parsed.
    pub fn stat_fields(self) -> Option<(&'static str, &'static [StatField])> {
        match self {
            Self::VehicleHandling => Some((HANDLING_FIELDS, handling_fields())),
            Self::WeaponStats => Some((WEAPON_FIELDS, weapon_fields())),
            Self::AmmoStats => Some((AMMO_FIELDS, ammo_fields())),
            _ => None,
        }
    }
}

/// 一项参数的改法：mul 乘以倍数，set 换成固定数值。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StatEdit {
    /// 原值乘以这个倍数。
    Mul(f64),
    /// 直接改成这个数值。
    Set(f64),
}

impl StatField {
    pub fn apply(&self, edit: StatEdit, old: f64) -> f64 {
        let value = match edit {
            StatEdit::Mul(factor) => old * factor,
            StatEdit::Set(value) => value,
        };
        let value = value.clamp(self.min, self.max);
        if self.whole { value.round() } else { value }
    }

    /// Turns the number in the file into the one shown, and back.
    pub fn shown(&self, value: f64) -> f64 {
        if self.per_minute { 60.0 / value } else { value }
    }
}

/// Vehicle or weapon name, then field id, then the change.
pub type StatEdits = BTreeMap<String, BTreeMap<String, StatEdit>>;

pub fn validate_stats(label: &str, value: &Value, fields: &[StatField]) -> Result<Value, KitError> {
    let invalid = |detail: String| KitError::InvalidStats {
        label: label.to_string(),
        detail,
    };
    let mut edits: StatEdits =
        serde_json::from_value(value.clone()).map_err(|e| invalid(e.to_string()))?;
    edits.retain(|_, own| !own.is_empty());
    for (vehicle, own) in &edits {
        for (id, edit) in own {
            let field = fields
                .iter()
                .find(|field| &field.id == id)
                .ok_or_else(|| invalid(format!("{vehicle} 的 {id} 不是可以修改的参数")))?;
            let (value, min, max) = match *edit {
                StatEdit::Mul(factor) => (factor, 0.0, MAX_FACTOR),
                StatEdit::Set(value) => (value, field.min, field.max),
            };
            if !field.only.is_empty() && !field.only.contains(vehicle) {
                return Err(invalid(format!("{vehicle} 没有 {id} 这一项")));
            }
            if !(min..=max).contains(&value) {
                return Err(invalid(format!(
                    "{vehicle} 的 {id} 是 {value}，需要在 {min} 到 {max} 之间"
                )));
            }
        }
    }
    serde_json::to_value(edits).map_err(|e| invalid(e.to_string()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::{StatEdit, handling_fields, weapon_fields};

    fn validate(value: &serde_json::Value) -> Result<serde_json::Value, super::KitError> {
        super::validate_stats("x", value, handling_fields())
    }

    #[test]
    fn checks_fields_and_limits() {
        let ok =
            json!({"ADDER": {"fMass": {"mul": 1.5}, "fSteeringLock": {"set": 60}}, "BATI": {}});
        let edits = validate(&ok).unwrap();
        assert!(edits.get("BATI").is_none());
        assert_eq!(edits["ADDER"]["fMass"], json!({"mul": 1.5}));
        assert!(validate(&json!({"LECTRO": {"skydiveJump": {"set": 1}}})).is_ok());
        for bad in [
            json!([]),
            json!({"ADDER": {"skydiveJump": {"set": 1}}}),
            json!({"ADDER": {"nope": {"mul": 1}}}),
            json!({"ADDER": {"fMass": {"add": 1}}}),
            json!({"ADDER": {"fMass": {"mul": 11}}}),
            json!({"ADDER": {"fSteeringLock": {"set": 91}}}),
        ] {
            assert!(validate(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ammo_editor_reaches_only_the_reserve() {
        let check = |value| {
            let (_, fields) = super::ParamType::AmmoStats.stat_fields().unwrap();
            super::validate_stats("x", &value, fields)
        };
        assert!(check(json!({"AMMO_SNIPER_EXPLOSIVE": {"AmmoMax": {"set": 9999}}})).is_ok());
        assert!(check(json!({"WEAPON_PISTOL": {"Damage": {"mul": 2}}})).is_err());
        assert!(check(json!({"WEAPON_PISTOL": {"ClipSize": {"mul": 2}}})).is_err());
    }

    #[test]
    fn fire_rate_is_shown_per_minute() {
        let rate = weapon_fields()
            .iter()
            .find(|f| f.id == "TimeBetweenShots")
            .unwrap();
        assert!(
            (rate.shown(0.04) - 1500.0).abs() < 1e-6 && (rate.shown(1500.0) - 0.04).abs() < 1e-9
        );
    }

    #[test]
    fn results_stay_inside_the_limits() {
        let field = |id| handling_fields().iter().find(|f| f.id == id).unwrap();
        assert_eq!(
            field("nInitialDriveGears").apply(StatEdit::Mul(1.3), 5.0),
            7.0
        );
        assert_eq!(field("fSteeringLock").apply(StatEdit::Mul(9.0), 40.0), 90.0);
        assert_eq!(field("fly.fYawMult").apply(StatEdit::Mul(2.0), -0.5), -1.0);
    }
}
