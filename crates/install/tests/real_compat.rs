#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{env, fs, path::PathBuf, process::Command, sync::Arc, time::Instant};

use install::{
    DetectSource, FileIdentity, FileStamp, FontBaselineCache, InstallStatus, InstallerState,
    VANILLA_ASSETS, detect_installation, detect_steam_game_dir, has_game_exe, hash_files_parallel,
    load_state_file, read_install_marker, save_state, validate_font_baseline, verify_game_exe,
};
use rage::crypto::NgKeys;
use serde_json::Value;

fn env_or_default(var: &str, default: &str) -> Option<PathBuf> {
    let path = env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default));
    path.exists().then_some(path)
}

const NODE_STATE_COMPAT_SCRIPT: &str = r#"
const fs = require("fs");
function deepEqual(a, b) {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== typeof b) return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((v, i) => deepEqual(v, b[i]));
  }
  if (typeof a === "object") {
    const ka = Object.keys(a).sort(), kb = Object.keys(b).sort();
    return ka.length === kb.length && ka.every((k, i) => k === kb[i] && deepEqual(a[k], b[k]));
  }
  return false;
}
const [rustPath, origPath] = process.argv.slice(1);
const a = JSON.parse(fs.readFileSync(rustPath, "utf8"));
const b = JSON.parse(fs.readFileSync(origPath, "utf8"));
if (!deepEqual(a, b) || a.installed.length !== b.installed.length) {
  console.error("Node semantic compatibility mismatch");
  process.exit(1);
}
if (b.backup && b.backup["update.rpf"] && a.backup["update.rpf"].mtimeMs !== b.backup["update.rpf"].mtimeMs) {
  console.error("update.rpf mtimeMs mismatch");
  process.exit(1);
}
console.log("NODE_STATE_COMPAT_OK installed=" + a.installed.length + " keys=" + Object.keys(a).length);
"#;

#[test]
fn real_state_json_bidirectional_compatibility_with_node() {
    let Some(home) = env_or_default("RUST_REAL_INSTALLER_HOME", r"D:\03_Installers\安装器")
    else {
        return;
    };
    let state_path = home.join("backup").join("state.json");
    if !state_path.is_file() {
        return;
    }

    let original: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    let loaded = load_state_file(&state_path);

    let tmp_backup = PathBuf::from(r"D:\AI-Outputs\_tmp\rust-install-a")
        .join(format!("compat-{}", std::process::id()));
    fs::create_dir_all(&tmp_backup).unwrap();
    save_state(&tmp_backup, &loaded).unwrap();

    let roundtrip_path = tmp_backup.join("state.json");
    let roundtrip: Value =
        serde_json::from_str(&fs::read_to_string(&roundtrip_path).unwrap()).unwrap();
    assert_eq!(
        roundtrip, original,
        "Rust state.json roundtrip must have 0 semantic diff"
    );

    let out = Command::new("node")
        .args(["-e", NODE_STATE_COMPAT_SCRIPT])
        .arg(&roundtrip_path)
        .arg(&state_path)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&tmp_backup);
    assert!(
        out.status.success(),
        "Node compat check failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    eprintln!("{}", String::from_utf8_lossy(&out.stdout).trim());
}

#[test]
fn real_vanilla_backup_parallel_hash_and_stamps() {
    let Some(home) = env_or_default("RUST_REAL_INSTALLER_HOME", r"D:\03_Installers\安装器")
    else {
        return;
    };
    let backup = home.join("backup");
    let paths: Vec<PathBuf> = VANILLA_ASSETS.iter().map(|a| backup.join(a.name)).collect();
    if !paths.iter().all(|p| p.is_file()) {
        return;
    }

    let state = load_state_file(&backup.join("state.json"));
    for asset in VANILLA_ASSETS {
        let p = backup.join(asset.name);
        let stamp = FileStamp::from_path(&p).unwrap();
        assert_eq!(stamp.size, asset.size);
        if let Some(recorded) = state.backup.get(asset.name) {
            assert!(
                stamp.matches(*recorded),
                "{}: floor stamp {:?} != state.json {:?}",
                asset.name,
                stamp,
                recorded
            );
        }
        assert!(FileIdentity::from_path(&p).unwrap().is_some());
    }

    let t0 = Instant::now();
    let digests = hash_files_parallel(&paths).unwrap();
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    for (asset, digest) in VANILLA_ASSETS.iter().zip(digests.iter()) {
        assert_eq!(digest, asset.sha256, "SHA-256 mismatch for {}", asset.name);
    }

    // Also verify `validate_font_baseline` cold + cached hit.
    let cache = FontBaselineCache::default();
    let t1 = Instant::now();
    validate_font_baseline(&backup, Some(&cache)).unwrap();
    let cold_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let t2 = Instant::now();
    validate_font_baseline(&backup, Some(&cache)).unwrap();
    let warm_ms = t2.elapsed().as_secs_f64() * 1000.0;

    eprintln!(
        "REAL_BACKUP_HASH parallel_3_files={elapsed_ms:.1}ms font_baseline_cold={cold_ms:.1}ms font_baseline_cached={warm_ms:.3}ms"
    );
}

#[test]
fn real_game_dir_detection_and_exe_check() {
    let game_dir = env_or_default(
        "RUST_GAME",
        r"E:\SteamLibrary\steamapps\common\Grand Theft Auto V Enhanced",
    )
    .or_else(detect_steam_game_dir);
    let Some(game_dir) = game_dir else {
        return;
    };
    if !has_game_exe(&game_dir) {
        return;
    }

    let t0 = Instant::now();
    let exe = verify_game_exe(&game_dir, None).unwrap();
    let exe_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(exe.path, game_dir.join("GTA5_Enhanced.exe"));

    if let Some(home) = env_or_default("RUST_REAL_INSTALLER_HOME", r"D:\03_Installers\安装器") {
        let backup = home.join("backup");
        let container = home.join("GTA5增强版字体包安装器.exe");
        let keys = container
            .is_file()
            .then(|| NgKeys::from_container(&container).ok())
            .flatten()
            .map(Arc::new);
        let det = detect_installation(&game_dir, &backup, None, keys.clone());
        let marker = read_install_marker(&game_dir.join("update").join("update.rpf"), keys.clone());
        let empty = InstallerState::default();
        let det_marker_only = detect_installation(&game_dir, &backup, Some(&empty), keys);
        if marker.is_some() {
            assert_eq!(det_marker_only.status, InstallStatus::Installer);
            assert_eq!(det_marker_only.source, Some(DetectSource::Marker));
        }
        eprintln!(
            "REAL_GAME_CHECK dir={} exe_matched={} exe_ms={exe_ms:.1}ms status={:?} source={:?} installed={} marker_present={} marker_only_source={:?}",
            game_dir.display(),
            exe.matched,
            det.status,
            det.source,
            det.installed.len(),
            marker.is_some(),
            det_marker_only.source
        );
    }
}
