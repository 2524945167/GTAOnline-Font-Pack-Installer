//! Parameter-driven kit generators (traffic, explosion, nightBoost).

use std::collections::BTreeMap;

use engine::kit::{ConfigGenerator, GeneratorKind, Kit, KitError};
use serde_json::{Map, Value, json};

const GAME: &str = "update.rpf/common/data/gameconfig.xml";
const DISPATCH: &str = "update.rpf/common/data/dispatch.meta";

pub struct Generator;

impl ConfigGenerator for Generator {
    fn generate(
        &self,
        kind: GeneratorKind,
        kit: &Kit,
        params: &BTreeMap<String, Value>,
    ) -> Result<Map<String, Value>, KitError> {
        let config = match kind {
            GeneratorKind::Traffic => traffic(params),
            GeneratorKind::TrafficCars => crate::traffic::build_traffic_cars_config(params, kit)?,
            GeneratorKind::Explosion => explosion(params, kit),
            GeneratorKind::NightBoost => night_boost(params),
        };
        Ok(config)
    }
}

/// Appends the default night baseline rule to every `exclusive: "style"` kit (`withNightBaseline191`)
/// unless the kit sets `nightBaseline: false`.
pub fn with_night_baseline(kit: &mut Kit) {
    if kit.exclusive.as_deref() != Some("style") || !kit.night_baseline {
        return;
    }
    let mut rules = match kit.config.remove("tcNight") {
        None => Vec::new(),
        Some(Value::Array(items)) => items,
        Some(other) => vec![other],
    };
    rules.push(night_baseline());
    kit.config.insert("tcNight".into(), Value::Array(rules));
}

fn night_baseline() -> Value {
    json!({
        "cols": [0, 1, 11, 12],
        "min": {
            "light_natural_amb_down_intensity": 0.06,
            "light_natural_amb_up_intensity": 0.05,
            "sky_moon_iten": 2
        },
        "scale": { "light_dir_mult": 1.5 },
        "add": { "postfx_exposure": 0.25 }
    })
}

fn night_boost(params: &BTreeMap<String, Value>) -> Map<String, Value> {
    let strength = param(params, "nightBoost") / 50.0;
    if strength == 0.0 {
        return Map::new();
    }
    let mut config = Map::new();
    config.insert(
        "tcNight".into(),
        json!([{
            "cols": [0, 1, 11, 12],
            "min": {
                "light_natural_amb_down_intensity": 0.06 * (1.0 + strength),
                "light_natural_amb_up_intensity": 0.05 * (1.0 + strength)
            },
            "scale": { "light_dir_mult": 1.0 + (1.5 - 1.0) * strength },
            "add": { "postfx_exposure": 0.25 * strength }
        }]),
    );
    config
}

fn param(params: &BTreeMap<String, Value>, name: &str) -> f64 {
    params.get(name).and_then(Value::as_f64).unwrap_or(1.0)
}

fn explosion(params: &BTreeMap<String, Value>, kit: &Kit) -> Map<String, Value> {
    let (shake, radius) = (param(params, "shakeAmp"), param(params, "radius"));
    let mut config = Map::new();
    let mut pso = Map::new();
    if shake != 1.0 {
        pso.insert("camShake".into(), json!(shake));
    }
    if radius != 1.0 {
        pso.insert("endRadius".into(), json!(radius));
        let values: Map<_, _> = ["mpchristmas2018", "mpsmuggler", "spupgrade"]
            .into_iter()
            .map(|dlc| {
                (
                    format!("update.rpf/dlc_patch/{dlc}/common/data/explosion.meta"),
                    json!({"endRadius": radius}),
                )
            })
            .collect();
        config.insert("xmlScale".into(), Value::Object(values));
    }
    if !pso.is_empty() {
        config.insert(
            "psoMul".into(),
            json!({"update.rpf/x64/data/metadata/explosion.ymt": {"CExplosionTagData": pso}}),
        );
    }
    // Unlike the multipliers, a missing switch means off.
    if params.contains_key("shakeOff") && param(params, "shakeOff") != 0.0 {
        config.insert("replaceFiles".into(), json!({"update.rpf\\x64\\data\\metadata\\cameras.ymt": kit.dir.join("data/cameras.ymt")}));
    }
    config
}

fn traffic(params: &BTreeMap<String, Value>) -> Map<String, Value> {
    let mut config = Map::new();
    let values = traffic_values(params);
    if !values.is_empty() {
        config.insert("xmlValues".into(), json!({(GAME): values}));
    }
    let cars = param(params, "traffic_cars").max(1.0);
    let vehicles = cars.max(param(params, "traffic_parked"));
    let peds = cars.max(param(params, "traffic_peds"));
    let mut pools = Map::new();
    if vehicles > 1.0 {
        pools.insert(
            "Vehicles".into(),
            json!(((300.0 * vehicles + 0.5).floor() as u64).min(1000)),
        );
        pools.insert(
            "VehicleStruct".into(),
            json!(((200.0 * vehicles + 0.5).floor() as u64).min(1000)),
        );
    }
    if peds > 1.0 {
        pools.insert(
            "Peds".into(),
            json!(((256.0 * peds + 0.5).floor() as u64).min(512)),
        );
    }
    if !pools.is_empty() {
        config.insert("poolSizes".into(), Value::Object(pools));
    }
    let police = param(params, "traffic_police");
    if police == 0.0 {
        config.insert("xmlAll".into(), json!({(DISPATCH): {"NumPedsToSpawn": 0}}));
    } else {
        if police != 1.0 {
            config.insert(
                "xmlScale".into(),
                json!({(DISPATCH): {"NumPedsToSpawn": police}}),
            );
        }
        let delay = param(params, "traffic_delay");
        if delay != 1.0 {
            let rules: Map<_, _> = [
                ("LawSpawnDelayMin", [20.0, 10.0, 10.0]),
                ("LawSpawnDelayMax", [30.0, 20.0, 20.0]),
            ]
            .into_iter()
            .map(|(tag, values)| {
                (
                    delay_xml(tag, values),
                    json!(delay_xml(tag, values.map(|v| v * delay))),
                )
            })
            .collect();
            config.insert("textAll".into(), json!({(DISPATCH): rules}));
        }
    }
    config
}

fn traffic_values(params: &BTreeMap<String, Value>) -> Map<String, Value> {
    let f = |name| param(params, name);
    let mut values = Map::new();
    let mut set = |base: &str, base_value: u32, value: u32, scale: f64, minimum: u32| {
        for (key, original) in [(format!("{base}_Base"), base_value), (base.into(), value)] {
            set_value(&mut values, key, original, scale, minimum);
        }
    };
    let cars = f("traffic_cars");
    set("VehicleAmbientDensityMultiplier", 66, 100, cars, 0);
    set(
        "VehicleParkedDensityMultiplier",
        50,
        100,
        f("traffic_parked"),
        0,
    );
    set(
        "VehicleLowPrioParkedDensityMultiplier",
        50,
        100,
        f("traffic_lowprio"),
        0,
    );
    let limit = cars.max(1.0) * f("traffic_limit");
    set("VehicleUpperLimit", 40, 130, limit, 10);
    set(
        "VehicleParkedUpperLimit",
        40,
        100,
        f("traffic_parked").max(1.0) * f("traffic_parked_limit"),
        10,
    );
    set(
        "VehicleMaxCreationDistance",
        225,
        255,
        f("traffic_range"),
        0,
    );
    set(
        "VehicleKeyholeShapeOuterRadius",
        185,
        215,
        f("traffic_range"),
        0,
    );
    set(
        "VehicleMaxCreationDistanceOffscreen",
        50,
        50,
        f("traffic_offscreen"),
        0,
    );
    set("AmbientPedsMultiplier", 70, 100, f("traffic_peds"), 0);
    set("PedsForVehicles", 75, 75, f("traffic_riders"), 0);
    set_value(&mut values, "VehicleUpperLimitMP".into(), 60, limit, 10);
    values
}

fn set_value(
    values: &mut Map<String, Value>,
    key: String,
    original: u32,
    scale: f64,
    minimum: u32,
) {
    let value = ((f64::from(original) * scale + 0.5).floor() as u32).max(minimum);
    if value != original {
        values.insert(key, json!(value));
    }
}

fn delay_xml(tag: &str, [slow, medium, fast]: [f64; 3]) -> String {
    format!(
        "<{tag}>\r\n\t\t<SLOW value=\"{slow:.1}\"/>\r\n\t\t<MEDIUM value=\"{medium:.1}\"/>\r\n\t\t<FAST value=\"{fast:.1}\"/>\r\n\t</{tag}>"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::with_night_baseline;

    fn style(extra: serde_json::Value) -> engine::kit::Kit {
        let mut raw = json!({"id": "look", "exclusive": "style", "config": {}});
        if let (Some(obj), Some(more)) = (raw.as_object_mut(), extra.as_object()) {
            obj.extend(more.clone());
        }
        engine::kit::parse_kit_json(raw, std::path::PathBuf::new(), None)
            .unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn night_baseline_can_be_skipped() {
        let mut kit = style(json!({}));
        with_night_baseline(&mut kit);
        assert!(kit.config.contains_key("tcNight"));

        let mut kit = style(json!({"nightBaseline": false}));
        with_night_baseline(&mut kit);
        assert!(!kit.config.contains_key("tcNight"));
    }
}
