#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use engine::kit::{
    ConfigGenerator, GeneratorKind, Kit, KitError, Locale, NightBaseline, NoopGenerator, ParamType,
    apply_params, normalize_color, normalize_switch, parse_cli_set_arg, parse_color_str,
    parse_kit_json, validate_font_size_percent, validate_selected_font_sizes,
};
use serde_json::{Map, Value, json};

static NEXT_TMP_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_TMP_ID.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(r"D:\AI-Outputs\_tmp\rust-p2a-unit")
            .join(format!("{tag}-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn color_number_switch_and_font_size_validation() {
    assert_eq!(parse_color_str("#adbdff"), Some(vec![173, 189, 255]));
    assert_eq!(parse_color_str("adbdff80"), Some(vec![173, 189, 255, 128]));
    assert_eq!(
        parse_color_str("10, 20、30，40"),
        Some(vec![10, 20, 30, 40])
    );
    assert_eq!(parse_color_str("256,0,0"), None);
    assert_eq!(parse_color_str("10,20"), None);

    assert_eq!(
        normalize_color(&json!([1, 2, 3, 40]), false),
        Some([1, 2, 3, 255])
    );
    assert_eq!(
        normalize_color(&json!([1, 2, 3, 40]), true),
        Some([1, 2, 3, 40])
    );

    assert_eq!(normalize_switch("s", &json!(true)).unwrap(), 1);
    assert_eq!(normalize_switch("s", &json!(0)).unwrap(), 0);
    assert!(normalize_switch("s", &json!(2)).is_err());

    assert_eq!(
        validate_font_size_percent("bodyFontPercent", &json!(85)).unwrap(),
        85
    );
    assert_eq!(
        validate_font_size_percent("enFontPercent", &json!(115)).unwrap(),
        115
    );
    assert!(validate_font_size_percent("enFontPercent", &json!(87)).is_err());
    assert!(validate_font_size_percent("enFontPercent", &json!(120)).is_err());
}

#[test]
fn cli_set_parsing_supports_at_file_and_all_param_types() {
    let tmp = TempDir::new("cli-set");
    let styles_file = tmp.path().join("styles.json");
    fs::write(&styles_file, "\u{feff}{\"intruder\":{\"plates\":[8,12]}}").unwrap();

    let kit = parse_kit_json(
        json!({
            "id": "mixed",
            "params": [
                { "id": "col", "default": [1, 2, 3] },
                { "id": "amp", "type": "number", "min": 0, "max": 5, "default": 1 },
                { "id": "flag", "type": "switch", "default": 0 },
                { "id": "cars", "type": "vehicles", "default": [] },
                { "id": "styles", "type": "vehicleStyles", "default": {} },
                { "id": "vcols", "type": "vehicleColors", "default": [] }
            ],
            "config": {}
        }),
        tmp.path().to_path_buf(),
        None,
    )
    .unwrap();
    let kits = vec![kit];

    assert_eq!(
        parse_cli_set_arg("col=#010203", &kits).unwrap().1,
        json!([1, 2, 3])
    );
    assert_eq!(parse_cli_set_arg("amp=2.5", &kits).unwrap().1, json!(2.5));
    assert!(parse_cli_set_arg("amp=6", &kits).is_err());
    assert_eq!(parse_cli_set_arg("flag=true", &kits).unwrap().1, json!(1));
    assert_eq!(
        parse_cli_set_arg("cars= Blista, Panto , ", &kits)
            .unwrap()
            .1,
        json!(["blista", "panto"])
    );
    let at_arg = format!("styles=@{}", styles_file.display());
    assert_eq!(
        parse_cli_set_arg(&at_arg, &kits).unwrap().1,
        json!({"intruder":{"plates":[8,12]}})
    );
    assert_eq!(
        parse_cli_set_arg("vcols=[{\"id\":1}]", &kits).unwrap().1,
        json!([{"id":1}])
    );
    assert_eq!(
        parse_cli_set_arg("bodyFontPercent=95", &kits).unwrap().1,
        json!(95)
    );
    assert!(parse_cli_set_arg("no_equals", &kits).is_err());
    assert!(parse_cli_set_arg("unknown=1", &kits).is_err());
}

struct MockGenerator;

impl ConfigGenerator for MockGenerator {
    fn generate(
        &self,
        kind: GeneratorKind,
        _kit: &Kit,
        params: &BTreeMap<String, Value>,
    ) -> Result<Map<String, Value>, KitError> {
        let mut cfg = Map::new();
        cfg.insert(
            "genKind".to_string(),
            Value::String(kind.as_str().to_string()),
        );
        cfg.insert(
            "seen".to_string(),
            Value::Object(params.clone().into_iter().collect()),
        );
        Ok(cfg)
    }
}

struct MockNightBaseline;

impl NightBaseline for MockNightBaseline {
    fn apply(&self, kit: &mut Kit) {
        if kit.exclusive.as_deref() == Some("style") {
            kit.config
                .insert("tcNight".to_string(), json!([{"cols": [0, 1, 11, 12]}]));
        }
    }
}

fn write_temp_vehicle_kit_data(dir: &std::path::Path) {
    let data_dir = dir.join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::write(
        data_dir.join("appearance.json"),
        r#"{"vehicles":{"intruder":{}}}"#,
    )
    .unwrap();
    std::fs::write(
        data_dir.join("color-stock.json"),
        r#"{"types":{"normal":0,"matte":3},"colors":[],"gen9":[]}"#,
    )
    .unwrap();
}

#[test]
fn apply_params_substitutes_colors_and_invokes_generator() {
    let color_kit = parse_kit_json(
        json!({
            "id": "hud-c",
            "params": [
                { "id": "cAlpha", "default": [10, 20, 30, 40] },
                { "id": "cOpaque", "default": [10, 20, 30, 40] }
            ],
            "config": {
                "hudColors": { "HUD_COLOUR_BLUE": "{{cAlpha}}" },
                "playerListColour": "{{cOpaque}}"
            }
        }),
        PathBuf::from("hud-c"),
        None,
    )
    .unwrap();
    let tmp_dir = PathBuf::from("D:/AI-Outputs/_tmp/rust-p6-kit-params-test");
    write_temp_vehicle_kit_data(&tmp_dir);
    let gen_kit = parse_kit_json(
        json!({
            "id": "cars",
            "generator": "trafficCars",
            "params": [
                { "id": "cars_list", "type": "vehicles", "default": ["blista"] },
                { "id": "cars_colors", "type": "vehicleColors", "default": [] },
                { "id": "cars_style", "type": "vehicleStyles", "appearance": "data/appearance.json", "default": {} }
            ],
            "config": {}
        }),
        tmp_dir.clone(),
        None,
    )
    .unwrap();
    assert_eq!(gen_kit.params[0].param_type, ParamType::Vehicles);

    let mut raw = BTreeMap::new();
    raw.insert(
        "cars_colors".to_string(),
        json!([{"id": "c1", "rgb": "#112233", "type": "matte"}]),
    );
    raw.insert(
        "cars_style".to_string(),
        json!({"intruder":{"plates":[8],"liveries":[0]}}),
    );
    let out = apply_params(&[color_kit, gen_kit], &raw, Locale::ZhCn, &MockGenerator).unwrap();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    assert_eq!(
        out[0].config["hudColors"]["HUD_COLOUR_BLUE"],
        json!([10, 20, 30, 40])
    );
    assert_eq!(out[0].config["playerListColour"], json!([10, 20, 30, 255]));
    assert_eq!(out[1].config["genKind"], json!("trafficCars"));
    assert_eq!(out[1].config["seen"]["cars_list"], json!(["blista"]));
    assert_eq!(
        out[1].config["seen"]["cars_style"],
        json!({"intruder":{"plates":[8]}})
    );
}

#[test]
fn night_baseline_hook_and_selected_font_size_checks() {
    let mut style_kit = parse_kit_json(
        json!({ "id": "style-vanilla", "exclusive": "style", "config": {} }),
        PathBuf::from("style"),
        None,
    )
    .unwrap();
    MockNightBaseline.apply(&mut style_kit);
    assert!(style_kit.config.contains_key("tcNight"));

    let base_kit = parse_kit_json(
        json!({ "id": "base-gta6", "config": {} }),
        PathBuf::from("base-gta6"),
        None,
    )
    .unwrap();
    let mut raw = BTreeMap::new();
    assert_eq!(
        validate_selected_font_sizes(std::slice::from_ref(&base_kit), &raw).unwrap(),
        Some((100, 100))
    );
    raw.insert("enFontPercent".to_string(), json!(92));
    assert!(validate_selected_font_sizes(&[base_kit], &raw).is_err());

    let noop = apply_params(&[style_kit], &BTreeMap::new(), Locale::ZhCn, &NoopGenerator).unwrap();
    assert_eq!(noop.len(), 1);
}

#[test]
fn choices_take_some_of_the_options() {
    let raw = json!({
        "id": "weather", "config": {"weathers": "{{weathers}}"},
        "params": [{
            "id": "weathers", "label": "天气", "type": "choices", "default": ["RAIN"],
            "options": [
                {"id": "RAIN", "label": {"zh_CN": "雨天", "en": "Rain"}},
                {"id": "FOGGY", "label": "大雾"},
                {"id": "SNOW", "label": "下雪"}
            ]
        }]
    });
    let kits = [parse_kit_json(raw, PathBuf::new(), None).unwrap()];
    let shown = engine::kit::params_for_ui(&kits[0], Locale::En);
    assert_eq!(
        shown[0]["options"][0],
        json!({"id": "RAIN", "label": "Rain"})
    );
    let weathers = |params: BTreeMap<String, Value>| {
        apply_params(&kits, &params, Locale::ZhCn, &NoopGenerator)
            .map(|kits| kits[0].config["weathers"].clone())
    };
    assert_eq!(weathers(BTreeMap::new()).unwrap(), json!(["RAIN"]));
    let picked = parse_cli_set_arg("weathers=SNOW, RAIN", &kits).unwrap();
    let picked = weathers(BTreeMap::from([picked])).unwrap();
    assert_eq!(picked, json!(["RAIN", "SNOW"]));
    for wrong in [json!([]), json!(["HAIL"]), json!("RAIN")] {
        let result = weathers(BTreeMap::from([("weathers".to_string(), wrong)]));
        assert!(matches!(result, Err(KitError::InvalidChoices { .. })));
    }
}
