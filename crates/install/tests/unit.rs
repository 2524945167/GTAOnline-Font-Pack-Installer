#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, UNIX_EPOCH},
};

use install::{
    DetectSource, FileIdentity, FileStamp, GameAssetRecord, InstallError, InstallStatus,
    InstallerState, Language, LanguageChoice, LanguageMode, ProcessChecker, VANILLA_ASSETS,
    classify_process_names, detect_installation, ensure_vanilla_backups, floor_unix_millis,
    has_game_exe, language_from_locale_tag, load_language, load_state, normalize_game_dir,
    parse_steam_library_paths, resolve_game_dir, save_state, set_language, validate_font_baseline,
    verify_game_exe, write_json_durably,
};
use serde_json::{Value, json};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(r"D:\AI-Outputs\_tmp\rust-install-a")
            .join(format!("{tag}-{}-{seq}", std::process::id()));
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
fn file_stamp_floors_sub_millisecond_and_identity_roundtrips() {
    // 1234.9999 ms must floor to 1234, never round up to 1235.
    let ts = UNIX_EPOCH + Duration::from_nanos(1_234_999_900);
    assert_eq!(floor_unix_millis(ts), 1234);

    let tmp = TempDir::new("stamps");
    let file = tmp.path().join("sample.bin");
    fs::write(&file, b"hello-world").unwrap();

    let stamp = FileStamp::from_path(&file).unwrap();
    assert_eq!(stamp.size, 11);
    assert!(stamp.matches(FileStamp::from_path(&file).unwrap()));

    let id = FileIdentity::from_path(&file).unwrap().unwrap();
    assert_eq!(id.size, 11);
    let formatted = id.to_stamp_string();
    assert_eq!(FileIdentity::parse(&formatted), Some(id));
    assert_eq!(
        FileIdentity::from_path(&tmp.path().join("missing.bin")).unwrap(),
        None
    );
}

#[test]
fn state_json_preserves_unknown_fields_and_falls_back_on_error() {
    let tmp = TempDir::new("state");
    let backup = tmp.path().join("backup");

    // Missing or malformed state.json returns empty default state.
    assert_eq!(load_state(&backup), InstallerState::default());
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("state.json"), "{broken json").unwrap();
    assert_eq!(load_state(&backup), InstallerState::default());

    let raw = json!({
        "gameDir": "E:\\Games\\GTAV",
        "installed": ["base-gta6"],
        "unknownTop": { "nested": 42 },
        "root": { "files": [], "backed": [], "absent": [], "customRoot": true },
        "installCache": { "inputsKey": "abc", "outputs": ["1:2:3:4"], "update2": null, "extraCache": 7 }
    });
    write_json_durably(&backup.join("state.json"), &raw, true).unwrap();

    let loaded = load_state(&backup);
    assert_eq!(loaded.game_dir.as_deref(), Some("E:\\Games\\GTAV"));
    assert_eq!(
        loaded.extra.get("unknownTop"),
        Some(&json!({ "nested": 42 }))
    );

    let out_dir = tmp.path().join("out");
    save_state(&out_dir, &loaded).unwrap();
    let written: Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(written, raw);
}

#[test]
fn settings_json_handles_manual_auto_and_preserves_other_keys() {
    let tmp = TempDir::new("settings");
    let settings_path = tmp.path().join("settings.json");
    fs::write(&settings_path, r#"{ "theme": "dark" }"#).unwrap();

    assert_eq!(language_from_locale_tag("zh-CN"), Language::ZhCn);
    assert_eq!(language_from_locale_tag("ja-JP"), Language::Jp);
    assert_eq!(language_from_locale_tag("ko-KR"), Language::Ko);
    assert_eq!(language_from_locale_tag("de-DE"), Language::En);
    assert!(LanguageChoice::parse("fr").is_err());

    assert!(install::load_settings(tmp.path()).1);
    install::update_settings(tmp.path(), None, Some(false)).unwrap();
    let res = set_language(tmp.path(), LanguageChoice::Manual(Language::Jp)).unwrap();
    assert_eq!(res.language, Language::Jp);
    assert_eq!(res.language_mode, LanguageMode::Manual);
    assert_eq!(load_language(tmp.path()), res);

    let saved: Value = serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(saved["language"], "jp");
    assert_eq!(saved["theme"], "dark");

    // Switching to `auto` removes `"language"` while keeping `"theme"`.
    let auto = set_language(tmp.path(), LanguageChoice::Auto).unwrap();
    assert_eq!(auto.language_mode, LanguageMode::Auto);
    let after: Value = serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert!(after.get("language").is_none());
    assert_eq!(after["theme"], "dark");
    assert_eq!(after["verifyGameFiles"], false);
    let (language, verify) = install::update_settings(
        tmp.path(),
        Some(LanguageChoice::Manual(Language::Ko)),
        Some(true),
    )
    .unwrap();
    assert_eq!(language.language, Language::Ko);
    assert!(verify);
    assert_eq!(install::load_settings(tmp.path()), (language, true));
}

#[test]
fn game_dir_vdf_parsing_and_exe_warning() {
    let vdf = r#"
"libraryfolders"
{
    "0" { "path" "C:\\Program Files (x86)\\Steam" }
    "1"
    {
        "PATH" "E:\\SteamLibrary"
    }
}
"#;
    let libs = parse_steam_library_paths(vdf);
    assert_eq!(
        libs,
        vec![
            PathBuf::from(r"C:\Program Files (x86)\Steam"),
            PathBuf::from(r"E:\SteamLibrary")
        ]
    );

    let tmp = TempDir::new("game-exe");
    let game = tmp.path().join("game");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join("GTA5_Enhanced.exe"), b"fake-exe").unwrap();

    assert!(has_game_exe(&game));
    assert_eq!(
        normalize_game_dir(&game.join("GTA5_Enhanced.exe")).unwrap(),
        game
    );
    let state = InstallerState {
        game_dir: Some(game.to_string_lossy().into_owned()),
        ..InstallerState::default()
    };
    assert_eq!(resolve_game_dir(None, &state), Some(game.clone()));

    // Mismatched EXE produces a warning but succeeds.
    let exe_check = verify_game_exe(&game, None).unwrap();
    assert!(!exe_check.matched);
    assert!(
        exe_check
            .warning
            .as_deref()
            .is_some_and(|w| w.contains("1158"))
    );
}

#[test]
fn detection_branches_and_baseline_errors() {
    let tmp = TempDir::new("game-detect");
    let game = tmp.path().join("game");
    let backup = tmp.path().join("backup");
    fs::create_dir_all(game.join("update")).unwrap();
    let mut state = InstallerState::default();

    // Missing update.rpf -> Missing.
    assert_eq!(
        detect_installation(&game, &backup, Some(&state), None).status,
        InstallStatus::Missing
    );

    // Non-vanilla update.rpf without record/marker -> Modified.
    let upd = game.join("update").join("update.rpf");
    fs::write(&upd, b"modified").unwrap();
    assert_eq!(
        detect_installation(&game, &backup, Some(&state), None).status,
        InstallStatus::Modified
    );

    // Matching record stamp -> Installer (Record).
    let stamp = FileStamp::from_path(&upd).unwrap();
    state.installed = vec!["base-gta6".to_string()];
    state.installed_stamp = Some(stamp);
    let det = detect_installation(&game, &backup, Some(&state), None);
    assert_eq!(det.status, InstallStatus::Installer);
    assert_eq!(det.source, Some(DetectSource::Record));

    // Matching cached vanilla record -> Vanilla.
    state.game.insert(
        "update.rpf".to_string(),
        GameAssetRecord::from_stamp(stamp, true),
    );
    assert_eq!(
        detect_installation(&game, &backup, Some(&state), None).status,
        InstallStatus::Vanilla
    );

    // Baseline check rejects missing exe first, then non-vanilla game without backup.
    fs::write(game.join("update").join("update2.rpf"), b"x").unwrap();
    fs::write(game.join("rpf.cache"), b"x").unwrap();
    state.game.clear();
    assert!(matches!(
        ensure_vanilla_backups(&game, &backup, None, &mut state),
        Err(InstallError::MissingGameFile(_))
    ));
    fs::write(game.join("GTA5_Enhanced.exe"), b"fake-exe").unwrap();
    assert!(matches!(
        ensure_vanilla_backups(&game, &backup, None, &mut state),
        Err(InstallError::MissingVanillaAsset { .. })
    ));
    assert!(matches!(
        validate_font_baseline(&backup, None),
        Err(InstallError::FontBaselineMissing { .. })
    ));
    assert_eq!(VANILLA_ASSETS.len(), 3);
}

#[test]
fn process_classifier_and_cached_checker() {
    let classified = classify_process_names([
        "explorer.exe",
        "GTA5_Enhanced.exe",
        "Launcher.exe",
        "PlayGTAV.exe",
        "BEService.exe",
    ]);
    assert!(classified.game);
    assert!(classified.launcher);
    assert!(classified.play_gtav);
    assert!(classified.battleye);
    assert!(classified.any_running());
    assert_eq!(classified.matched.len(), 4);

    let checker = ProcessChecker::default();
    let _ = checker.is_game_running_cached();
    let _ = checker.check_related_processes();
}
