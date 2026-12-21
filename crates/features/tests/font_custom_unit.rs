#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use features::font_custom::{
    Error, PlanRequest, Recipe, RemoveRequest, Source, catalog, import, list_imports, remove,
    validate_recipe,
};
use serde_json::{Value, json};

fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = PathBuf::from("D:/AI-Outputs/_tmp/rust-p5/unit").join(format!(
        "{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct Guard(PathBuf);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn catalog_schema_and_availability() {
    let root = Guard(temp_dir("catalog"));
    let backup = root.0.join("backup");
    let kits = root.0.join("kits");
    fs::create_dir_all(&backup).unwrap();
    fs::create_dir_all(kits.join("base/base/data")).unwrap();
    fs::write(kits.join("base/base/data/fontmap.xml"), "<fontmap/>").unwrap();

    let value = serde_json::to_value(catalog(&backup, &kits)).unwrap();
    assert_eq!(value["schemaVersion"], 1);
    assert_eq!(value["gameBuild"], "1158");
    assert_eq!(value["platforms"].as_array().unwrap().len(), 5);
    let positions = value["positions"].as_array().unwrap();
    assert_eq!(positions.len(), 5);
    let mut aliases = BTreeSet::new();
    for pos in positions {
        for alias in pos["aliases"].as_array().unwrap() {
            assert!(aliases.insert(alias.as_str().unwrap().to_owned()));
        }
    }
    assert_eq!(aliases.len(), 32);
    assert!(!aliases.contains("$RockstarTAG"));
    assert!(!aliases.contains("$GTAVLeaderboard"));
    assert_eq!(value["sources"].as_array().unwrap().len(), 4);
    assert_eq!(
        value["sizes"],
        json!({"min": 85, "max": 115, "step": 5, "default": 100})
    );
    assert_eq!(value["availability"]["vanilla"], false);
    assert_eq!(value["availability"]["classic"], true);
    assert_eq!(value["availability"]["gta6"], false);
    assert_eq!(value["availability"]["import"], cfg!(windows));
}

#[test]
fn recipe_and_plan_request_validation() {
    let empty: PlanRequest = serde_json::from_value(json!({})).unwrap();
    assert!(validate_recipe(&empty.font_custom).is_ok());
    assert_eq!(empty.sizes.body_font_percent, 100);
    assert_eq!(empty.sizes.en_font_percent, 100);
    assert!(!empty.sizes.bilingual_subtitles);

    let sha = format!("sha256:{}", "a".repeat(64));
    let valid: Recipe = serde_json::from_value(json!({
        "schemaVersion": 1,
        "positions": {
            "subtitles": {"source": "classic"},
            "cash": {"source": "import", "fontId": sha}
        }
    }))
    .unwrap();
    assert!(validate_recipe(&valid).is_ok());

    for bad in [
        json!({"schemaVersion": 2, "positions": {}}),
        json!({"schemaVersion": 1, "positions": {"unknown": {"source": "classic"}}}),
        json!({"schemaVersion": 1, "positions": {"cash": {"source": "import"}}}),
        json!({"schemaVersion": 1, "positions": {"cash": {"source": "import", "fontId": "../x"}}}),
        json!({"schemaVersion": 1, "positions": {"cash": {"source": "vanilla", "fontId": sha}}}),
    ] {
        let recipe: Recipe = serde_json::from_value(bad).unwrap();
        assert!(validate_recipe(&recipe).is_err());
    }

    for bad_json in [
        json!({"schemaVersion": 1, "positions": {"cash": {"source": "vanilla", "fontId": null}}}),
        json!({"schemaVersion": 1, "positions": {}, "extra": true}),
        json!({"schemaVersion": 1}),
    ] {
        assert!(serde_json::from_value::<Recipe>(bad_json).is_err());
    }
    assert!(serde_json::from_value::<PlanRequest>(json!({"font_custom": null})).is_err());
}

#[test]
fn legacy_recipe_maps_onto_alias_groups() {
    let sha = format!("sha256:{}", "b".repeat(64));
    let legacy: Recipe = serde_json::from_value(json!({
        "schemaVersion": 1,
        "positions": {
            "hud_area": {"source": "vanilla"},
            "hud_district": {"source": "gta6"},
            "hud_street": {"source": "classic"},
            "hud_help": {"source": "classic"},
            "subtitles": {"source": "gta6"},
            "general_ui": {"source": "vanilla"},
            "player_list": {"source": "vanilla"},
            "player_rank": {"source": "import", "fontId": sha},
            "cash": {"source": "classic"},
            "timer": {"source": "vanilla"}
        }
    }))
    .unwrap();
    assert!(validate_recipe(&legacy).is_ok());

    let normalized = legacy.normalized();
    assert!(validate_recipe(&normalized).is_ok());
    assert_eq!(normalized.choice("general_ui").source, Source::Gta6);
    assert_eq!(normalized.choice("hud_places").source, Source::Gta6);
    assert_eq!(normalized.choice("condensed").source, Source::Import);
    assert_eq!(
        normalized.choice("condensed").font_id.as_deref(),
        Some(sha.as_str())
    );
    assert_eq!(normalized.choice("cash").source, Source::Classic);
    assert_eq!(normalized.choice("timer").source, Source::Vanilla);
    assert!(!normalized.positions.contains_key("timer"));
    assert!(!normalized.positions.contains_key("subtitles"));
    assert!(!normalized.positions.contains_key("hud_district"));
}

#[test]
fn import_dedup_corrupt_skip_and_remove_guard() {
    let arial = Path::new("C:/Windows/Fonts/arial.ttf");
    if !arial.is_file() {
        return;
    }
    let root = Guard(temp_dir("imports"));
    let backup = root.0.join("backup");

    let bad_ext = root.0.join("font.woff2");
    fs::write(&bad_ext, b"dummy").unwrap();
    assert!(import(&backup, &bad_ext).is_err());

    let first = import(&backup, arial).unwrap();
    let second = import(&backup, arial).unwrap();
    assert_eq!(first, second);
    assert!(first.bmp_glyphs.is_some());

    let listed = list_imports(&backup);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].font_id, first.font_id);
    assert!(listed[0].bmp_glyphs.is_none());

    // Corrupt entries must be skipped without breaking valid records.
    let imports_root = backup.join("font-imports");
    fs::create_dir_all(imports_root.join("not-a-sha")).unwrap();
    let broken = imports_root.join("0".repeat(64));
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("metadata.json"), "{broken json").unwrap();
    assert_eq!(list_imports(&backup).len(), 1);

    let in_use: Recipe = serde_json::from_value(json!({
        "schemaVersion": 1,
        "positions": {"cash": {"source": "import", "fontId": first.font_id}}
    }))
    .unwrap();
    let req = RemoveRequest {
        font_id: first.font_id.clone(),
    };
    assert!(matches!(
        remove(&backup, &req, Some(&in_use)),
        Err(Error::FontInUse)
    ));
    assert!(remove(&backup, &req, None).unwrap().removed);
    assert!(!remove(&backup, &req, None).unwrap().removed);
    assert!(list_imports(&backup).is_empty());
}

#[test]
fn import_accepts_any_os2_fstype() {
    let arial = Path::new("C:/Windows/Fonts/arial.ttf");
    if !arial.is_file() {
        return;
    }
    let root = Guard(temp_dir("fstype"));
    let backup = root.0.join("backup");
    let source = fs::read(arial).unwrap();
    let os2_offset = find_os2_fstype_offset(&source).unwrap();

    let flags = [2u16, 4, 0x100, 0x108, 0x200, 0x208];
    for flag in flags {
        let mut patched = source.clone();
        patched[os2_offset..os2_offset + 2].copy_from_slice(&flag.to_be_bytes());
        let file = root.0.join(format!("fstype-{flag:x}.ttf"));
        fs::write(&file, &patched).unwrap();
        assert_eq!(import(&backup, &file).unwrap().fs_type, flag);
    }
    assert_eq!(list_imports(&backup).len(), flags.len());
    let _: Value = serde_json::to_value(catalog(&backup, &root.0.join("kits"))).unwrap();
}

fn find_os2_fstype_offset(bytes: &[u8]) -> Option<usize> {
    let count = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    for i in 0..count {
        let at = 12 + i * 16;
        if &bytes[at..at + 4] == b"OS/2" {
            let offset =
                u32::from_be_bytes([bytes[at + 8], bytes[at + 9], bytes[at + 10], bytes[at + 11]])
                    as usize;
            return Some(offset + 8);
        }
    }
    None
}
