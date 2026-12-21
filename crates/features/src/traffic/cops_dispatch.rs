//! `dispatch.meta` police car swap (`trafficCopsDispatch191` as shipped up to 1.2.2).
//!
//! 1.2.3 removed deselected models from every dispatch set and left empty responses; players with
//! a custom list could then no longer join public sessions. The police car sets are the only ones
//! rewritten again, and every response keeps a vehicle.

use std::{collections::HashSet, sync::LazyLock};

use regex::{Captures, Regex};

static SETS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)(<Vehicle>\s*<Name>([^<]+)</Name>\s*<ConditionalVehicleSets>)(.*?)(</ConditionalVehicleSets>)",
    )
    .unwrap_or_else(|_| unreachable!())
});
static ITEM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<Item>.*?</Item>").unwrap_or_else(|_| unreachable!()));
static MODELS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(<VehicleModels>)(\s*)<Vehicle>[^<]*</Vehicle>(?:\s*<Vehicle>[^<]*</Vehicle>)*")
        .unwrap_or_else(|_| unreachable!())
});
static ARMY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<ZoneType>\s*VEHICLE_RESPONSE_ARMY_BASE\s*</ZoneType>")
        .unwrap_or_else(|_| unreachable!())
});

/// Puts `cops` into every response of the named police sets, except the army base response.
pub fn patch_cops_dispatch(text: &str, cops: &[String], sets: &HashSet<String>) -> String {
    SETS_RE
        .replace_all(text, |caps: &Captures<'_>| {
            if !sets.contains(caps[2].trim()) {
                return caps[0].to_owned();
            }
            let body = ITEM_RE.replace_all(&caps[3], |item: &Captures<'_>| {
                if ARMY_RE.is_match(&item[0]) {
                    return item[0].to_owned();
                }
                MODELS_RE
                    .replace(&item[0], |m: &Captures<'_>| {
                        let rows: String = cops
                            .iter()
                            .map(|id| format!("{}<Vehicle>{id}</Vehicle>", &m[2]))
                            .collect();
                        format!("{}{rows}", &m[1])
                    })
                    .into_owned()
            });
            format!("{}{body}{}", &caps[1], &caps[4])
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = "<Vehicle>\n <Name>POLICE_CAR</Name>\n <ConditionalVehicleSets>\n  <Item>\n   <ZoneType>VEHICLE_RESPONSE_DEFAULT</ZoneType>\n   <VehicleModels>\n    <Vehicle>police</Vehicle>\n    <Vehicle>police2</Vehicle>\n   </VehicleModels>\n  </Item>\n  <Item>\n   <ZoneType>VEHICLE_RESPONSE_ARMY_BASE</ZoneType>\n   <VehicleModels>\n    <Vehicle>crusader</Vehicle>\n   </VehicleModels>\n  </Item>\n </ConditionalVehicleSets>\n</Vehicle>\n<Vehicle>\n <Name>SWAT_JEEP</Name>\n <ConditionalVehicleSets>\n  <Item>\n   <VehicleModels>\n    <Vehicle>riot</Vehicle>\n   </VehicleModels>\n  </Item>\n </ConditionalVehicleSets>\n</Vehicle>\n";

    #[test]
    fn swaps_police_responses_and_keeps_the_rest() {
        let sets = HashSet::from(["POLICE_CAR".to_owned()]);
        let out = patch_cops_dispatch(META, &["sheriff".to_owned(), "pranger".to_owned()], &sets);
        assert!(out.contains(
            "<VehicleModels>\n    <Vehicle>sheriff</Vehicle>\n    <Vehicle>pranger</Vehicle>\n   </VehicleModels>"
        ));
        assert!(out.contains("<Vehicle>crusader</Vehicle>"));
        assert!(out.contains("<Vehicle>riot</Vehicle>"));
        assert!(!out.contains("<Vehicle>police2</Vehicle>"));
    }
}
