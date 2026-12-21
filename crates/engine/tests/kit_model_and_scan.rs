#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use engine::kit::{
    KitError, KitTextTable, Locale, check_compatibility, is_valid_kit_id, parse_kit_json,
    scan_kits_dir, version_exceeds,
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
fn kit_id_and_version_rules() {
    assert!(is_valid_kit_id("base"));
    assert!(is_valid_kit_id("hud-slot-yellow"));
    assert!(is_valid_kit_id("0-test-9"));
    assert!(!is_valid_kit_id(""));
    assert!(!is_valid_kit_id("-leading"));
    assert!(!is_valid_kit_id("Upper"));
    assert!(!is_valid_kit_id("has_underscore"));

    assert!(!version_exceeds("1.0.0", "1.9.1"));
    assert!(!version_exceeds("1.9.1", "1.9.1"));
    assert!(version_exceeds("1.9.2", "1.9.1"));
    assert!(version_exceeds("2.0", "1.9.1"));
}

#[test]
fn kit_json_localization_tip_stripping_and_paths() {
    let table = KitTextTable::from_json_str(
        r#"{ "demo": ["Demo EN", "Desc EN", "デモ", "説明", "데모", "설명"] }"#,
    )
    .unwrap();
    let dir = PathBuf::from(r"D:\fake\kits\demo");
    let raw = json!({
        "id": "demo",
        "name": "示例中文",
        "desc": "示例说明",
        "tip": "legacy tip must be ignored",
        "replaces": ["old-demo"],
        "config": {
            "files": { "update.rpf/a.xml": "kit:data/a.xml" },
            "webText": "data/web-text.json"
        }
    });
    let kit = parse_kit_json(raw, dir.clone(), Some(&table)).unwrap();
    assert_eq!(kit.version, 1);
    assert_eq!(kit.min_installer, "1.0.0");
    assert_eq!(kit.replaces, vec!["old-demo"]);
    assert_eq!(kit.resolve_name(Locale::ZhCn), "示例中文");
    assert_eq!(kit.resolve_name(Locale::En), "Demo EN");
    assert_eq!(kit.resolve_desc(Locale::Jp), "説明");
    assert_eq!(kit.resolve_desc(Locale::Ko), "설명");
    assert_eq!(kit.problem, None);
    assert_eq!(
        kit.config["files"]["update.rpf/a.xml"],
        Value::String(
            dir.join("data")
                .join("a.xml")
                .to_string_lossy()
                .into_owned()
        )
    );
    assert_eq!(
        kit.config["webText"],
        json!([dir
            .join("data")
            .join("web-text.json")
            .to_string_lossy()
            .into_owned()])
    );
}

#[test]
fn kit_missing_translation_and_compatibility_problems() {
    let raw = json!({
        "id": "ysc-kit",
        "name": { "zh_CN": "仅中文" },
        "minInstaller": "1.9.1",
        "config": { "yscPatch": {} }
    });
    let kit = parse_kit_json(raw, PathBuf::from("ysc-kit"), None).unwrap();
    assert_eq!(kit.resolve_name(Locale::ZhCn), "仅中文");
    assert_eq!(kit.resolve_name(Locale::En), "仅中文");
    assert_eq!(kit.resolve_desc(Locale::En), "Translation unavailable");
    assert_eq!(kit.resolve_desc(Locale::ZhCn), "暂无翻译");
    assert!(
        kit.problem
            .as_deref()
            .is_some_and(|p| p.contains("yscPatch"))
    );

    let future = check_compatibility("2.0.0", &Map::new(), None);
    assert!(future.as_deref().is_some_and(|p| p.contains("v2.0.0")));
    let bad_gen = check_compatibility("1.0.0", &Map::new(), Some("unknownGen"));
    assert!(bad_gen.as_deref().is_some_and(|p| p.contains("unknownGen")));
}

#[test]
fn base_kit_injects_font_size_params_and_hud_infers_alpha() {
    let base = parse_kit_json(
        json!({
            "id": "base",
            "params": [{ "id": "enFontPercent", "type": "number", "default": 100 }],
            "config": {}
        }),
        PathBuf::from("base"),
        None,
    )
    .unwrap();
    let ids: Vec<&str> = base.params.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["bodyFontPercent", "enFontPercent"]);
    assert_eq!(base.params[0].min, Some(85.0));
    assert_eq!(base.params[0].max, Some(115.0));
    assert_eq!(base.params[0].step, Some(5.0));

    let hud = parse_kit_json(
        json!({
            "id": "hud-slot",
            "params": [
                { "id": "slotA", "default": [10, 20, 30] },
                { "id": "slotB", "default": [10, 20, 30] }
            ],
            "config": {
                "hudColors": { "HUD_COLOUR_BLUE": "{{slotA}}" },
                "playerListColour": "{{slotB}}"
            }
        }),
        PathBuf::from("hud-slot"),
        None,
    )
    .unwrap();
    assert!(hud.params[0].alpha);
    assert!(!hud.params[1].alpha);
}

#[test]
fn scan_stops_at_kit_json_sorts_by_order_and_rejects_duplicates() {
    let tmp = TempDir::new("scan");
    let a = tmp.path().join("group").join("kit-a");
    let nested = a.join("nested-ignored");
    let b = tmp.path().join("kit-b");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir_all(&b).unwrap();

    fs::write(
        a.join("kit.json"),
        r#"{ "id": "kit-a", "order": 10.5, "config": {} }"#,
    )
    .unwrap();
    // Nested kit.json inside an already-registered kit directory must be ignored.
    fs::write(
        nested.join("kit.json"),
        r#"{ "id": "ignored-child", "order": 1, "config": {} }"#,
    )
    .unwrap();
    fs::write(
        b.join("kit.json"),
        r#"{ "id": "kit-b", "order": 2.25, "config": {} }"#,
    )
    .unwrap();

    let kits = scan_kits_dir(tmp.path(), None).unwrap();
    let ids: Vec<&str> = kits.iter().map(|k| k.id.as_str()).collect();
    assert_eq!(ids, vec!["kit-b", "kit-a"]);

    let dup = tmp.path().join("dup");
    fs::create_dir_all(&dup).unwrap();
    fs::write(
        dup.join("kit.json"),
        r#"{ "id": "kit-b", "order": 3, "config": {} }"#,
    )
    .unwrap();
    assert!(matches!(
        scan_kits_dir(tmp.path(), None),
        Err(KitError::DuplicateKitId(id)) if id == "kit-b"
    ));

    fs::write(
        dup.join("kit.json"),
        r#"{ "id": "kit-c", "order": 3, "params": [{ "id": "shared" }], "config": {} }"#,
    )
    .unwrap();
    fs::write(
        b.join("kit.json"),
        r#"{ "id": "kit-b", "order": 2, "params": [{ "id": "shared" }], "config": {} }"#,
    )
    .unwrap();
    assert!(matches!(
        scan_kits_dir(tmp.path(), None),
        Err(KitError::DuplicateParamId(id)) if id == "shared"
    ));
}
