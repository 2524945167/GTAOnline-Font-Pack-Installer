#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use engine::{
    kit::{Kit, Locale, LocalizedText},
    ops::Error,
    vfs::{Source, Vfs},
};
use features::REGISTRY;
use serde_json::{Map, Value, json};

#[test]
fn registry_contains_all_p3_operations() {
    let expected = [
        "pickups",
        "gxt2Set",
        "texTint",
        "texClear",
        "tcCopy",
        "tcSet",
        "tcRow",
        "tcMul",
        "tcTint",
        "tcColumns",
        "tcVanilla",
        "tcNight",
        "cloudDensity",
        "tcModFrom",
        "tcModSet",
        "tcModAdd",
        "tcModVanilla",
        "tcModStrip",
        "tcModClear",
        "tcModWarm",
        "psoFloats",
        "psoMul",
        "mounts",
        "rpfReplace",
    ];
    for name in expected {
        assert!(
            REGISTRY.supports(name),
            "missing operation in REGISTRY: {name}"
        );
    }
}

#[test]
fn vfs_allows_direct_content_xml_writes_and_keeps_conflict_detection() {
    let mut vfs = Vfs::new([]);
    let src = |operation, name: &str| Source {
        operation,
        kits: vec![name.into()],
    };
    for path in [
        "update.rpf/content.xml",
        "update2.rpf/content.xml",
        "update.rpf/dlc_patch/content.xml",
    ] {
        vfs.stage(path, b"<C/>".to_vec(), src("files", "demo"))
            .unwrap();
        assert_eq!(vfs.read(path).unwrap(), b"<C/>");
    }
    assert!(matches!(
        vfs.stage(
            "update.rpf/content.xml",
            b"<M/>".to_vec(),
            src("mounts", "ps3-map")
        ),
        Err(Error::Conflict { .. })
    ));
}

#[test]
fn kit_merge_accepts_p3_night_baseline_and_generators() {
    // Smoke check that a style kit and a nightBoost kit merge cleanly with `engine::kit`.
    let make_kit = |id: &str, exclusive: Option<&str>, config: Map<String, Value>| Kit {
        id: id.into(),
        name: LocalizedText::LegacyZh(id.into()),
        desc: LocalizedText::LegacyZh(String::new()),
        version: 1,
        min_installer: "1.0.0".into(),
        group: None,
        order: 1.0,
        required: false,
        external: false,
        online: false,
        format: 1,
        auto_install: false,
        placement: None,
        tags: Vec::new(),
        night_baseline: true,
        priority: 0,
        exclusive: exclusive.map(str::to_owned),
        conflicts: Vec::new(),
        replaces: Vec::new(),
        default: false,
        game: None,
        generator: None,
        params: Vec::new(),
        config,
        parent: None,
        section: None,
        patch: false,
        dir: std::path::PathBuf::new(),
        problem: None,
    };

    let mut c1 = Map::new();
    c1.insert(
        "tcNight".into(),
        json!([{"cols":[0,1,11,12],"min":{"sky_moon_iten":2}}]),
    );
    let mut c2 = Map::new();
    c2.insert(
        "tcNight".into(),
        json!([{"cols":[0,1,11,12],"add":{"postfx_exposure":0.25}}]),
    );
    let kits = [
        make_kit("style-vanilla", Some("style"), c1),
        make_kit("tweak-night", None, c2),
    ];
    let merged = engine::kit::merge_and_validate(&kits, Locale::ZhCn)
        .unwrap()
        .into_config()
        .unwrap();
    let arr = merged.get("tcNight").unwrap().as_array().unwrap();
    assert_eq!(arr.len(), 2);
    let _unused: BTreeMap<String, Value> = BTreeMap::new();
}
