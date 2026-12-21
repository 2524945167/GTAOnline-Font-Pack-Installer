#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use engine::kit::{
    ConditionExpr, FeatureItemType, Kit, KitError, Locale, is_hidden, is_locked,
    merge_and_validate, migrate_replaces, option_kits_present, parse_features_str, parse_kit_json,
    safe_load_features, safe_parse_features, select_cli, select_fresh, select_gui,
};
use serde_json::{Value, json};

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

fn make_kit(val: Value) -> Kit {
    parse_kit_json(val, PathBuf::from("mem"), None).unwrap()
}

const SAMPLE_FEATURES: &str = r#"{
    "version": 1,
    "pages": [{
        "id": "main",
        "name": { "zh_CN": "主页", "en": "Main" },
        "items": [
            {
                "id": "style",
                "type": "choice",
                "options": [{
                    "id": "opt-a",
                    "name": "选项A",
                    "requiresKits": ["base-gta6"],
                    "kitsBy": { "of": "mode", "map": { "z": ["base-gta6"], "a": [] } },
                    "lock": ["mode=off"]
                }],
                "hide": ["mode=hidden"],
                "show": ["ready=yes"]
            },
            {
                "id": "colors",
                "type": "colors",
                "children": [
                    { "id": "c-wheel", "name": "轮盘", "kits": ["hud-wheel"] }
                ]
            }
        ]
    }]
}"#;

#[test]
fn features_parsing_kits_by_order_conditions_and_color_inference() {
    let kits = vec![
        make_kit(json!({ "id": "base-gta6", "config": {} })),
        make_kit(json!({
            "id": "hud-wheel",
            "params": [{ "id": "wheel", "default": [1, 2, 3] }],
            "config": {}
        })),
    ];

    let features = parse_features_str(SAMPLE_FEATURES, &kits).unwrap();
    assert_eq!(features.pages[0].name.resolve(Locale::En), "Main");
    let style = &features.pages[0].items[0];
    assert_eq!(style.item_type, FeatureItemType::Choice);
    let opt = &style.options[0];
    // Unmatched key falls back to the first JSON key ("z"), not alphabetical ("a").
    assert_eq!(
        opt.kits_by.as_ref().unwrap().resolve(Some("missing")),
        &["base-gta6"]
    );
    assert!(option_kits_present(opt, Some("z"), &kits));

    let visible = |k: &str| match k {
        "ready" => Some("yes"),
        "mode" => Some("on"),
        _ => None,
    };
    assert!(!is_hidden(&style.show, &style.hide, visible));
    assert!(!is_locked(&opt.lock, visible));
    assert!(is_locked(&opt.lock, |k| (k == "mode").then_some("off")));
    assert!(is_hidden(&style.show, &style.hide, |_| Some("no")));
    assert!(ConditionExpr::parse("badexpr").is_err());

    // Single-parameter color child auto-infers `param = "wheel"`.
    assert_eq!(
        features.pages[0].items[1].children[0].param.as_deref(),
        Some("wheel")
    );
}

#[test]
fn features_validation_errors_and_safe_load_semantics() {
    let kits = vec![make_kit(json!({
        "id": "hud-wheel",
        "params": [{ "id": "wheel", "default": [1, 2, 3] }],
        "config": {}
    }))];

    let dup_page = r#"{"version":1,"pages":[{"id":"p","items":[]},{"id":"p","items":[]}]}"#;
    assert!(matches!(
        parse_features_str(dup_page, &kits),
        Err(KitError::DuplicateFeaturePage(_))
    ));

    let dup_item = r#"{"version":1,"pages":[{"id":"p","items":[{"id":"i","type":"switch"},{"id":"i","type":"switch"}]}]}"#;
    assert!(matches!(
        parse_features_str(dup_item, &kits),
        Err(KitError::DuplicateFeatureItem(_))
    ));

    let bad_color = r#"{"version":1,"pages":[{"id":"p","items":[{"id":"c","type":"colors","children":[{"id":"cw","kits":["hud-wheel"],"param":"wrong"}]}]}]}"#;
    let (parsed, err) = safe_parse_features(bad_color, &kits);
    assert!(parsed.is_none());
    assert!(
        err.as_deref()
            .is_some_and(|e| e.starts_with("features.json: "))
    );

    let missing = PathBuf::from(r"D:\AI-Outputs\_tmp\rust-p2a-nonexistent\features.json");
    assert_eq!(safe_load_features(&missing, &kits), (None, None));
}

#[test]
fn migration_replaces_keeps_existing_and_avoids_chaining() {
    let kits = vec![
        make_kit(json!({ "id": "still-here", "config": {} })),
        make_kit(json!({ "id": "new-a", "replaces": ["old-a", "still-here"], "config": {} })),
        make_kit(json!({ "id": "new-b", "replaces": ["new-a"], "config": {} })),
    ];
    let migrated = migrate_replaces(
        &kits,
        &[
            "old-a".to_string(),
            "still-here".to_string(),
            "keep-other".to_string(),
        ],
    );
    // `old-a` removed (not in registry), `still-here` preserved (still in registry),
    // `new-a` added, and `new-b` does NOT chain-trigger from `new-a`.
    assert_eq!(migrated, vec!["still-here", "keep-other", "new-a"]);
}

#[test]
fn cli_fresh_and_gui_selection_rules() {
    let kits = vec![
        make_kit(
            json!({ "id": "base", "order": 0, "required": true, "default": true, "conflicts": ["base-gta6"], "config": {} }),
        ),
        make_kit(json!({ "id": "base-gta6", "order": 1, "conflicts": ["base"], "config": {} })),
        make_kit(json!({ "id": "style-vanilla", "order": 2, "exclusive": "style", "config": {} })),
        make_kit(
            json!({ "id": "style-vv", "order": 3, "exclusive": "style", "default": true, "config": {} }),
        ),
        make_kit(json!({ "id": "opt-a", "order": 4, "default": true, "config": {} })),
        make_kit(
            json!({ "id": "broken", "order": 5, "default": true, "minInstaller": "9.9.9", "config": {} }),
        ),
    ];

    // Default selection skips problem kits and picks default in exclusive group.
    let def: Vec<&str> = select_cli(&kits, None, None)
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    assert_eq!(def, vec!["base", "style-vv", "opt-a"]);

    // Installed base-gta6 drops required `base` via conflict resolution.
    let inst = vec!["base-gta6".to_string()];
    let from_inst: Vec<&str> = select_cli(&kits, None, Some(&inst))
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    assert_eq!(from_inst, vec!["base-gta6", "style-vv"]);

    // Explicit `all` includes non-exclusive kits (and problem kits), resolving conflicts in order.
    let all_arg = vec!["all".to_string()];
    let all: Vec<&str> = select_cli(&kits, Some(&all_arg), None)
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    assert_eq!(all, vec!["base", "style-vv", "opt-a", "broken"]);

    // GUI fresh selection picks `*-vanilla` in each exclusive group.
    let fresh: Vec<&str> = select_fresh(&kits).iter().map(|k| k.id.as_str()).collect();
    assert_eq!(fresh, vec!["style-vanilla"]);

    // GUI selection with installed non-base kit does not force-add `required` kit.
    let gui_inst = vec!["opt-a".to_string()];
    let gui: Vec<&str> = select_gui(&kits, &gui_inst)
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    assert_eq!(gui, vec!["style-vv", "opt-a"]);
}

#[test]
fn merge_and_validate_deep_merge_arrays_and_all_conflict_types() {
    let tmp = TempDir::new("merge");
    let tree_dir = tmp.path().join("tree");
    fs::create_dir_all(tree_dir.join("sub")).unwrap();
    fs::write(tree_dir.join("sub").join("a.txt"), "x").unwrap();

    let k1 = parse_kit_json(
        json!({
            "id": "k1",
            "name": "组件一",
            "exclusive": "g",
            "conflicts": ["k2"],
            "config": {
                "files": { "update.rpf/sub/a.txt": "kit:x" },
                "xmlValues": { "f.xml": { "same": 1, "diff": 10 } },
                "tcNight": [{ "cols": [0] }]
            }
        }),
        tmp.path().to_path_buf(),
        None,
    )
    .unwrap();
    let k2 = parse_kit_json(
        json!({
            "id": "k2",
            "name": "组件二",
            "exclusive": "g",
            "config": {
                "trees": [{ "from": "kit:tree", "to": "update.rpf" }],
                "xmlValues": { "f.xml": { "same": 1.0, "diff": 20, "extra": 30 } },
                "tcNight": [{ "cols": [1] }]
            }
        }),
        tmp.path().to_path_buf(),
        None,
    )
    .unwrap();

    let res = merge_and_validate(&[k1, k2], Locale::ZhCn).unwrap();
    // Shared equal scalar (`1` vs `1.0`) succeeds; array concatenates; deep object merges.
    assert_eq!(res.config["xmlValues"]["f.xml"]["same"], json!(1));
    assert_eq!(res.config["xmlValues"]["f.xml"]["extra"], json!(30));
    assert_eq!(res.config["tcNight"].as_array().unwrap().len(), 2);

    // Must report: duplicate target path, scalar conflict, explicit conflict, exclusive group.
    assert!(res.errors.iter().any(|e| e.contains("都替换了")));
    assert!(
        res.errors
            .iter()
            .any(|e| e.contains("都修改了 config.xmlValues.f.xml.diff"))
    );
    assert!(res.errors.iter().any(|e| e.contains("不能和")));
    assert!(res.errors.iter().any(|e| e.contains("只能选一个")));
    assert!(res.into_config().is_err());
}

#[test]
fn imported_kit_takes_over_a_shared_target() {
    let tmp = TempDir::new("priority");
    let kit = |id: &str, imported: bool| {
        let dir = tmp.path().join(id);
        fs::create_dir_all(&dir).unwrap();
        if imported {
            fs::write(dir.join(engine::kit::IMPORTED_FILE), "1765420000000").unwrap();
        }
        let raw =
            json!({"id": id, "config": {"files": {"update.rpf/a.ytd": format!("kit:{id}.ytd")}}});
        parse_kit_json(raw, dir, None).unwrap()
    };

    let res = merge_and_validate(&[kit("mine", true), kit("base", false)], Locale::ZhCn).unwrap();
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    assert_eq!(res.notes.len(), 1);
    let file = res.config["files"]["update.rpf/a.ytd"].as_str().unwrap();
    assert!(file.ends_with("mine.ytd"), "{file}");

    let res = merge_and_validate(&[kit("one", false), kit("two", false)], Locale::ZhCn).unwrap();
    assert!(res.errors.iter().any(|e| e.contains("都替换了")));
}
