#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use engine::kit::{
    Kit, KitTextTable, Locale, NoopGenerator, apply_params, merge_and_validate, migrate_replaces,
    safe_load_features, scan_kits_dir, select_cli, select_fresh, validate_selected_font_sizes,
};
use serde_json::Value;

fn env_or_default(var: &str, default: &str) -> Option<PathBuf> {
    let path = env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default));
    path.exists().then_some(path)
}

/// The kits shipped with the installer; whatever the user imported or made in the studio varies.
fn built_in_kits(home: &Path, text: Option<&KitTextTable>) -> Vec<Kit> {
    let mut kits = scan_kits_dir(&home.join("kits"), text).unwrap();
    kits.retain(|kit| kit.priority == 0);
    kits
}

fn load_kit_text() -> Option<KitTextTable> {
    let path = env_or_default(
        "RUST_KIT_TEXT",
        r"D:\AI-Outputs\Claude\GTA5-英文字体包\installer-1914\src\kit-text.json",
    )?;
    Some(KitTextTable::from_file(&path).unwrap())
}

#[test]
fn real_installer_kits_and_features_parse_cleanly() {
    let Some(home) = env_or_default("RUST_REAL_INSTALLER_HOME", r"D:\03_Installers\安装器")
    else {
        return;
    };
    let table = load_kit_text();
    let kits = built_in_kits(&home, table.as_ref());
    assert_eq!(kits.len(), 72);
    assert!(kits.iter().all(|k| k.problem.is_none()));

    let (features, err) = safe_load_features(&home.join("features.json"), &kits);
    assert_eq!(err, None);
    let features = features.unwrap();
    assert!(!features.pages.is_empty());

    let fresh: Vec<&str> = select_fresh(&kits).iter().map(|k| k.id.as_str()).collect();
    assert_eq!(
        fresh,
        vec![
            "style-vanilla",
            "traffic-vanilla",
            "traffic-variant-vanilla"
        ]
    );
}

#[test]
fn package_kits_and_features_parse_with_ysc_rejected() {
    let Some(pkg) = env_or_default(
        "RUST_PACKAGE_DIR",
        r"D:\AI-Outputs\Claude\GTA5-英文字体包\installer-1914\package",
    ) else {
        return;
    };
    let table = load_kit_text();
    let kits = scan_kits_dir(&pkg.join("kits"), table.as_ref()).unwrap();
    assert_eq!(kits.len(), 12);

    let ysc = kits
        .iter()
        .find(|k| k.id == "phone-instant-answer")
        .unwrap();
    assert!(
        ysc.problem
            .as_deref()
            .is_some_and(|p| p.contains("yscPatch"))
    );
    let ok_count = kits.iter().filter(|k| k.problem.is_none()).count();
    assert_eq!(ok_count, 11);

    let (features, err) = safe_load_features(&pkg.join("features.json"), &kits);
    assert_eq!(err, None);
    assert!(features.is_some());
}

#[test]
fn real_state_json_selection_matches_node_cli_and_merges_without_conflicts() {
    let Some(home) = env_or_default("RUST_REAL_INSTALLER_HOME", r"D:\03_Installers\安装器")
    else {
        return;
    };
    let state_path = home.join("backup").join("state.json");
    if !state_path.is_file() {
        return;
    }

    let kits = built_in_kits(&home, load_kit_text().as_ref());
    let (installed, params) = read_state_installed_and_params(&state_path);
    let existing: Vec<String> = migrate_replaces(&kits, &installed)
        .into_iter()
        .filter(|id| kits.iter().any(|k| k.id == *id))
        .collect();

    check_node_selection_reference(&kits);
    let owned: Vec<_> = select_cli(&kits, None, Some(&existing))
        .into_iter()
        .cloned()
        .collect();
    validate_selected_font_sizes(&owned, &params).unwrap();
    let resolved = apply_params(&owned, &params, Locale::ZhCn, &NoopGenerator).unwrap();
    let merged = merge_and_validate(&resolved, Locale::ZhCn).unwrap();
    assert!(
        merged.errors.is_empty(),
        "unexpected errors: {:?}",
        merged.errors
    );
}

fn check_node_selection_reference(kits: &[Kit]) {
    // Keep the Node --list reference separate from the user's mutable installation state.
    let reference: Vec<_> = EXPECTED_STATE_SELECTION
        .iter()
        .rev()
        .map(|id| (*id).to_owned())
        .collect();
    let selected_ids: Vec<&str> = select_cli(kits, None, Some(&reference))
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    assert_eq!(selected_ids, EXPECTED_STATE_SELECTION);

    let all_arg = vec!["all".to_string()];
    let all_ids: Vec<&str> = select_cli(kits, Some(&all_arg), Some(&reference))
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    assert_eq!(all_ids, EXPECTED_ALL_SELECTION);

    let vv_arg = vec!["style-visualv".to_string()];
    let vv_ids: Vec<&str> = select_cli(kits, Some(&vv_arg), Some(&reference))
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    assert_eq!(
        vv_ids,
        vec![
            "base",
            "style-visualv",
            "traffic-vanilla",
            "traffic-variant-vanilla"
        ]
    );
}

fn read_state_installed_and_params(path: &Path) -> (Vec<String>, BTreeMap<String, Value>) {
    let raw: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let installed = raw["installed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let params = raw["params"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    (installed, params)
}

const EXPECTED_STATE_SELECTION: &[&str] = &[
    "base-gta6",
    "bilingual-subtitles",
    "style-vanilla",
    "underwater-clear",
    "underwater-clear-vanilla",
    "tweak-night",
    "tweak-fog-vanilla",
    "clouds-vanilla",
    "tweak-nohalloween",
    "tweak-no-combat-camera-filters",
    "tweak-no-scope-filters",
    "tweak-no-security-camera-filters",
    "tweak-no-avenger-filters",
    "tweak-no-spectator-filters",
    "camshake-custom",
    "playerswitch",
    "no-scars",
    "press-e-pickup",
    "skip-logos",
    "menu-landing",
    "menu-language",
    "menu-targeting",
    "web-zh-hans",
    "hud-slot-waypoint",
    "hud-wheel",
    "hud-rank",
    "hud-dark",
    "hud-playerlist",
    "hud-banner",
    "hud-armor-jobs",
    "hud-slot-green",
    "hud-slot-greenlight",
    "hud-low-health",
    "hud-slot-yellow",
    "hud-slot-friendly",
    "traffic-custom",
    "traffic-cars-custom",
    "outfit-duffel-test",
];

const EXPECTED_ALL_SELECTION: &[&str] = &[
    "bilingual-subtitles",
    "base-custom",
    "underwater-clear",
    "underwater-clear-vanilla",
    "underwater-superclean-visualv",
    "lights",
    "sky",
    "ps3-map",
    "tex-weather",
    "streetlights",
    "tweak-night",
    "tweak-fog",
    "tweak-fog-vanilla",
    "tweak-fog-casino",
    "clouds-vanilla",
    "clouds-sunny",
    "clouds-night",
    "clouds-pro",
    "crx-roads",
    "rweu-thunderwind",
    "rweu-dust",
    "tweak-nohalloween",
    "tweak-no-combat-camera-filters",
    "tweak-no-scope-filters",
    "tweak-no-security-camera-filters",
    "tweak-no-avenger-filters",
    "tweak-no-spectator-filters",
    "weather-set",
    "camshake-custom",
    "camshake-off",
    "playerswitch",
    "no-scars",
    "press-e-pickup",
    "vehicle-handling",
    "weapon-stats",
    "skip-logos",
    "menu-landing",
    "menu-language",
    "menu-targeting",
    "web-zh-hans",
    "hud-slot-waypoint",
    "hud-wheel",
    "hud-rank",
    "hud-dark",
    "hud-playerlist",
    "hud-banner",
    "hud-armor-jobs",
    "hud-slot-green",
    "hud-slot-greenlight",
    "hud-low-health",
    "hud-slot-yellow",
    "hud-slot-friendly",
    "traffic-vanilla",
    "traffic-variant-vanilla",
    "outfit-duffel-test",
];
