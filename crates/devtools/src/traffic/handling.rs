//! Kit data for the vehicle handling editor: who uses which handling entry, and its stock numbers.

use std::collections::{BTreeMap, HashMap, HashSet};

use engine::kit::{StatField, handling_fields};
use rage::handling;
use serde_json::{Value, json};

use super::{
    assets::Assets,
    catalog::{CLASSES, Model},
    names::{Names, english},
    write_file,
};
use crate::Result;

const TABLE: &str = "handling.meta";

pub fn write(
    out: &std::path::Path,
    assets: &Assets,
    names: &Names,
    models: &[Model<'_>],
) -> Result<()> {
    let stock = stock_values(assets, models);
    let mut groups: BTreeMap<&str, Vec<&Model<'_>>> = BTreeMap::new();
    for model in models {
        if model.class != "rail" && stock.contains_key(&model.handling) {
            groups.entry(&model.handling).or_default().push(model);
        }
    }
    let mut vehicles: Vec<_> = groups
        .iter()
        .map(|(id, models)| {
            let main = models
                .iter()
                .find(|model| model.id.eq_ignore_ascii_case(id))
                .unwrap_or(&models[0]);
            let label = names
                .english_label(main.game_name)
                .unwrap_or_else(|| main.id.clone());
            let class = CLASSES.iter().position(|&class| main.class == class);
            (class, label, describe(id, main, models, names, &stock[*id]))
        })
        .collect();
    let collation = english()?;
    vehicles.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| collation.compare(&a.1, &b.1))
            .then_with(|| a.2["id"].as_str().cmp(&b.2["id"].as_str()))
    });
    let classes: Vec<_> = CLASSES
        .iter()
        .enumerate()
        .filter(|(i, _)| vehicles.iter().any(|vehicle| vehicle.0 == Some(*i)))
        .map(|(i, class)| json!({"id":class,"name":names.label(&format!("VEH_CLASS_{i}"))}))
        .collect();
    let catalog = json!({
        "classes": classes,
        "columns": handling_fields().iter().map(|field| &field.id).collect::<Vec<_>>(),
        "vehicles": vehicles.into_iter().map(|vehicle| vehicle.2).collect::<Vec<_>>(),
    });
    write_file(out, "handling.json", &serde_json::to_vec(&catalog)?)?;
    for asset in assets.named(TABLE) {
        if let Some(pack) = asset.pack("/dlcpacks/")
            && assets
                .named(TABLE)
                .all(|other| other.pack("update/update.rpf/dlc_patch/") != Some(pack))
        {
            write_file(out, &format!("handling/{pack}.meta"), &asset.data)?;
        }
    }
    Ok(())
}

/// Numbers per handling name; the copy in update.rpf wins over the DLC pack it patches.
fn stock_values(assets: &Assets, models: &[Model<'_>]) -> HashMap<String, Vec<Option<f64>>> {
    let mut flags: HashMap<&str, HashSet<&str>> = HashMap::new();
    for model in models {
        let own = flags.entry(&model.handling).or_default();
        own.extend(model.flags.split_whitespace());
    }
    let mut stock = HashMap::new();
    let mut tables: Vec<_> = assets.named(TABLE).collect();
    tables.sort_by_key(|asset| asset.path.starts_with("update/update.rpf/"));
    for asset in tables {
        let content = rage::text::latin1(&asset.data);
        for (name, entry) in handling::entries(&content) {
            let values = handling_fields()
                .iter()
                .map(|field| {
                    if !field.only.is_empty() {
                        return field.only.contains(&name).then_some(0.0);
                    }
                    if let Some(at) = handling::locate(&content, entry.clone(), &field.id).first() {
                        return handling::parse(&content[at.clone()]);
                    }
                    let unset = field.unset.as_ref()?;
                    let own = flags.get(name.as_str())?;
                    handling::gap(&content, entry.clone(), &field.id)?;
                    let used = unset.flags.iter().any(|flag| own.contains(flag.as_str()));
                    used.then_some(unset.value)
                })
                .collect();
            stock.insert(name, values);
        }
    }
    stock
}

fn describe(
    id: &str,
    main: &Model<'_>,
    models: &[&Model<'_>],
    names: &Names,
    stock: &[Option<f64>],
) -> Value {
    let kind = kind(main.vehicle_type);
    let values: Vec<_> = handling_fields()
        .iter()
        .zip(stock)
        .map(|(field, value)| value.filter(|_| applies(field, kind)))
        .collect();
    let mut vehicle = main.description(names, true);
    vehicle["id"] = json!(id);
    vehicle["values"] = json!(values);
    vehicle["models"] = models
        .iter()
        .map(|model| json!({"id": model.id, "name": names.label(model.game_name)}))
        .collect();
    vehicle
}

fn applies(field: &StatField, kind: &str) -> bool {
    field.kinds.is_empty() || field.kinds.iter().any(|k| k == kind)
}

fn kind(vehicle_type: &str) -> &'static str {
    match vehicle_type {
        "BIKE" | "BICYCLE" => "bike",
        "PLANE" => "plane",
        "HELI" | "BLIMP" => "heli",
        "BOAT" => "boat",
        "SUBMARINE" => "sub",
        _ => "road",
    }
}
