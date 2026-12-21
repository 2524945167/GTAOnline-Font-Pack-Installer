//! Unit tests for P6 vehicle parameter validation and catalog data APIs.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use engine::kit::{
    Kit, parse_cli_set_arg, parse_kit_json, scan_kits_dir, validate_vehicle_colors,
    validate_vehicle_list, validate_vehicle_styles,
};
use features::traffic::{
    build_traffic_cars_config, dlc_presence, traffic_catalog, traffic_dispatch_catalog,
    vehicle_appearance, vehicle_catalog,
};
use serde_json::{Value, json};

fn real_kits_dir() -> Option<PathBuf> {
    let dir = PathBuf::from("D:/03_Installers/安装器/kits");
    dir.is_dir().then_some(dir)
}

fn make_temp_vehicle_kit(dir: &Path) -> Kit {
    let data = dir.join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(
        data.join("color-stock.json"),
        r#"{"types":{"normal":0,"matte":3},"colors":[],"gen9":[]}"#,
    )
    .unwrap();
    fs::write(
        data.join("appearance.json"),
        r#"{"vehicles":{"blista":{},"adder":{}}}"#,
    )
    .unwrap();
    parse_kit_json(
        json!({
            "id": "traffic-cars-custom",
            "generator": "trafficCars",
            "params": [
                {"id": "cars_colors", "type": "vehicleColors", "default": []},
                {"id": "cars_style", "type": "vehicleStyles", "appearance": "data/appearance.json", "default": {}}
            ],
            "config": {}
        }),
        dir.to_path_buf(),
        None,
    )
    .unwrap()
}

#[test]
fn vehicle_list_validation_rules() {
    let ok = validate_vehicle_list("车型", &json!(["blista", "adder", "blista", "s95"])).unwrap();
    assert_eq!(ok, vec!["blista", "adder", "s95"]);

    assert!(validate_vehicle_list("车型", &json!("blista")).is_err());
    assert!(validate_vehicle_list("车型", &json!(["Blista"])).is_err());
    assert!(validate_vehicle_list("车型", &json!(["bad-id"])).is_err());
    assert!(validate_vehicle_list("车型", &json!([""])).is_err());
    let too_many: Vec<Value> = (0..1001).map(|i| json!(format!("v{i}"))).collect();
    assert!(validate_vehicle_list("车型", &Value::Array(too_many)).is_err());
}

#[test]
fn vehicle_colors_validation_rules() {
    let tmp = PathBuf::from("D:/AI-Outputs/_tmp/rust-p6-colors-test");
    let kit = make_temp_vehicle_kit(&tmp);

    let valid = json!([{"id": "myred1", "rgb": "#FF00AA", "type": "matte"}]);
    assert_eq!(validate_vehicle_colors(&kit, &valid).unwrap().len(), 1);
    assert!(
        validate_vehicle_colors(&kit, &json!([]))
            .unwrap()
            .is_empty()
    );
    assert!(
        validate_vehicle_colors(
            &kit,
            &json!([{"id": "BAD", "rgb": "#000000", "type": "normal"}])
        )
        .is_err()
    );
    assert!(
        validate_vehicle_colors(
            &kit,
            &json!([{"id": "c1", "rgb": "#12345", "type": "normal"}])
        )
        .is_err()
    );
    assert!(
        validate_vehicle_colors(
            &kit,
            &json!([{"id": "c1", "rgb": "#112233", "type": "unknown"}])
        )
        .is_err()
    );
    assert!(
        validate_vehicle_colors(
            &kit,
            &json!([
                {"id": "dup", "rgb": "#112233", "type": "normal"},
                {"id": "dup", "rgb": "#445566", "type": "normal"}
            ])
        )
        .is_err()
    );
    let over_32: Vec<Value> = (0..33)
        .map(|i| json!({"id": format!("c{i}"), "rgb": "#112233", "type": "normal"}))
        .collect();
    assert!(validate_vehicle_colors(&kit, &Value::Array(over_32)).is_err());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn vehicle_styles_validation_and_cli_bom() {
    let tmp = PathBuf::from("D:/AI-Outputs/_tmp/rust-p6-styles-test");
    let kit = make_temp_vehicle_kit(&tmp);
    let style_param = &kit.params[1];

    let parsed = validate_vehicle_styles(
        &kit,
        style_param,
        &json!({
            "blista": {
                "colors": [[0, 222, "myred1", 1]],
                "plates": [0, 12],
                "liveries": [0, 1]
            },
            "adder": {"plates": []}
        }),
    )
    .unwrap();
    assert_eq!(parsed["blista"].plates.as_deref(), Some(&[0, 12][..]));
    assert_eq!(parsed["adder"].plates.as_deref(), Some(&[][..]));

    assert!(
        validate_vehicle_styles(&kit, style_param, &json!({"blista": {"colors": []}})).is_err()
    );
    assert!(
        validate_vehicle_styles(
            &kit,
            style_param,
            &json!({"blista": {"colors": [[0, 223, 0, 0]]}})
        )
        .is_err()
    );
    assert!(
        validate_vehicle_styles(&kit, style_param, &json!({"blista": {"plates": [13]}})).is_err()
    );
    assert!(
        validate_vehicle_styles(&kit, style_param, &json!({"blista": {"plates": [1, 1]}})).is_err()
    );
    assert!(
        validate_vehicle_styles(&kit, style_param, &json!({"unknown": {"plates": [0]}})).is_err()
    );
    assert!(validate_vehicle_styles(&kit, style_param, &json!({"blista": {"extra": []}})).is_err());

    let bom_file = tmp.join("styles.json");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(br#"{"blista":{"plates":[5]}}"#);
    fs::write(&bom_file, bytes).unwrap();
    let (k, v) = parse_cli_set_arg(&format!("cars_style=@{}", bom_file.display()), &[kit]).unwrap();
    assert_eq!(k, "cars_style");
    assert_eq!(v, json!({"blista": {"plates": [5]}}));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn real_traffic_catalog_apis() {
    let Some(kits_dir) = real_kits_dir() else {
        return;
    };
    let kits = scan_kits_dir(&kits_dir, None).unwrap();
    let car_kit = kits.iter().find(|k| k.id == "traffic-cars-custom").unwrap();

    assert!(traffic_catalog(car_kit).unwrap().get("vehicles").is_some());
    assert!(
        traffic_dispatch_catalog(car_kit)
            .unwrap()
            .get("legacySelection")
            .is_some()
    );

    let fake_game = std::env::temp_dir().join("rust-p6-dlc-presence-test");
    fs::create_dir_all(fake_game.join("update/x64/dlcpacks")).unwrap();
    assert!(dlc_presence(Some(&fake_game)).is_some());
    assert!(dlc_presence(Some(Path::new("D:/AI-Outputs/_tmp/nonexistent-game-dir"))).is_none());

    let api_cat = vehicle_catalog(&kits, Some(&fake_game)).unwrap();
    let dlc_missing = api_cat["vehicles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v.get("pack").is_some())
        .unwrap();
    assert_eq!(dlc_missing.get("missing"), Some(&Value::Bool(true)));
    assert!(api_cat.get("dispatch").is_some());

    let api_app = vehicle_appearance(&kits).unwrap();
    for key in ["palette", "plates", "custom", "types", "vehicles"] {
        assert!(api_app.get(key).is_some(), "missing appearance key {key}");
    }
    let _ = fs::remove_dir_all(&fake_game);
}

#[test]
fn real_legacy_dispatch_migration() {
    let Some(kits_dir) = real_kits_dir() else {
        return;
    };
    let kits = scan_kits_dir(&kits_dir, None).unwrap();
    let car_kit = kits.iter().find(|k| k.id == "traffic-cars-custom").unwrap();

    let default_cars = car_kit
        .params
        .iter()
        .find(|p| p.id == "cars_list")
        .unwrap()
        .default
        .clone();
    let mut default_params = BTreeMap::new();
    default_params.insert("cars_list".into(), default_cars.clone());
    assert!(
        build_traffic_cars_config(&default_params, car_kit)
            .unwrap()
            .is_empty()
    );

    let with_cops = |cops: Value| {
        let mut params = BTreeMap::new();
        params.insert("cars_list".into(), default_cars.clone());
        params.insert("cops_list".into(), cops);
        build_traffic_cars_config(&params, car_kit).unwrap()
    };
    assert!(with_cops(json!(["police", "police2", "police3"])).is_empty());
    assert!(with_cops(json!(["ambulance", "firetruk"])).is_empty());

    let custom = with_cops(json!(["sheriff", "ambulance", "pranger"]));
    let dispatch = &custom["popVehicles"]["dispatch"];
    assert_eq!(dispatch["cops"], json!(["pranger", "sheriff"]));
    assert_eq!(
        dispatch["policeSets"],
        json!(["POLICE_CAR", "POLICE_ROAD_BLOCK_CARS"])
    );
}
