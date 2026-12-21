#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use engine::kit::Locale;
use install::{InstallOutcome, InstallRequest, RestoreRequest, hash_file_sha256, install, restore};
use rage::{
    crypto::NgKeys,
    rpf::{Archive, CrashPoint},
    zip::{CompressionMethod, ZipWriter},
};
use serde_json::{Value, json};

pub const REAL_BACKUP: &str = r"D:\03_Installers\安装器\backup";
pub const REAL_KITS: &str = r"D:\03_Installers\安装器\kits";
pub const REAL_EXE: &str =
    r"E:\SteamLibrary\steamapps\common\Grand Theft Auto V Enhanced\GTA5_Enhanced.exe";
pub const REAL_COMMON: &str =
    r"E:\SteamLibrary\steamapps\common\Grand Theft Auto V Enhanced\common.rpf";
pub const REAL_CONTAINER: &str = r"D:\03_Installers\安装器\GTA5增强版字体包安装器.exe";
pub const NODE_CLI: &str = r"D:\AI-Outputs\Claude\GTA5-英文字体包\installer-1914\dev\cli.cjs";

pub struct Sandbox {
    pub root: PathBuf,
    pub home: PathBuf,
    pub game: PathBuf,
}

impl Sandbox {
    /// Creates a fully isolated sandbox under `D:\AI-Outputs\_tmp\rust-p7\` using FULL COPIES
    /// (never hard links) for all mutable game and backup files.
    pub fn create(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::var_os("P7_SANDBOX_ROOT")
            .map_or_else(
                || PathBuf::from(r"D:\AI-Outputs\_tmp\rust-p7"),
                PathBuf::from,
            )
            .join(format!("e2e-{label}-{}-{nanos}", std::process::id()));
        let home = root.join("home");
        let game = root.join("game");
        fs::create_dir_all(home.join("backup")).unwrap();
        fs::create_dir_all(home.join("kits")).unwrap();
        fs::create_dir_all(game.join("update")).unwrap();

        // Full copies of vanilla game assets (never hard links!).
        let backup = Path::new(REAL_BACKUP);
        fs::copy(backup.join("update.rpf"), game.join("update/update.rpf")).unwrap();
        fs::copy(backup.join("update2.rpf"), game.join("update/update2.rpf")).unwrap();
        fs::copy(backup.join("rpf.cache"), game.join("rpf.cache")).unwrap();
        fs::copy(REAL_EXE, game.join("GTA5_Enhanced.exe")).unwrap();
        fs::copy(REAL_COMMON, game.join("common.rpf")).unwrap();

        // Copy only the 5 small real kits needed for P7 E2E parity.
        let kits_to_copy = [
            ("base/base", "base/base"),
            ("interface/hud-dark", "interface/hud-dark"),
            ("visual/tweak-fog", "visual/tweak-fog"),
            ("traffic/traffic-custom", "traffic/traffic-custom"),
            ("style/bilingual-subtitles", "style/bilingual-subtitles"),
        ];
        let real_kits = Path::new(REAL_KITS);
        for (src_rel, dst_rel) in kits_to_copy {
            copy_dir_recursive(&real_kits.join(src_rel), &home.join("kits").join(dst_rel));
        }
        Self { root, home, game }
    }

    pub fn run_node(&self, args: &[&str], extra_env: &[(&str, &str)]) -> (i32, String, f64) {
        let tmp = self.root.join("node-tmp");
        let _ = fs::create_dir_all(&tmp);
        let start = Instant::now();
        let mut cmd = Command::new("node");
        cmd.arg(NODE_CLI)
            .arg(&self.home)
            .arg(REAL_CONTAINER)
            .args(args)
            .env("FONTPACK_DEV_OUT", self.root.join("installer-dev.cjs"))
            .env("NODE_DISABLE_COMPILE_CACHE", "1")
            .env("TEMP", &tmp)
            .env("TMP", &tmp)
            .env("TMPDIR", &tmp);
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        let out = cmd.output().expect("failed to launch node");
        let secs = start.elapsed().as_secs_f64();
        let code = out.status.code().unwrap_or(-1);
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (code, combined, secs)
    }

    pub fn run_rust_install(
        &self,
        kits: &[&str],
        params: BTreeMap<String, Value>,
        crash: Option<CrashPoint>,
    ) -> (Result<InstallOutcome, install::InstallError>, f64) {
        let req = InstallRequest {
            home_dir: self.home.clone(),
            game_dir: self.game.clone(),
            kit_ids: kits.iter().map(|s| (*s).to_owned()).collect(),
            extra_kits: Vec::new(),
            params,
            locale: Locale::ZhCn,
            vanilla_dir: None,
            key_container: Some(PathBuf::from(REAL_CONTAINER)),
            product_version: None,
            skip_process_check: true,
            verify_game_files: true,
            crash_point: crash,
        };
        let start = Instant::now();
        let res = install(&req, None);
        (res, start.elapsed().as_secs_f64())
    }

    pub fn run_rust_restore(
        &self,
    ) -> (Result<install::RestoreOutcome, install::InstallError>, f64) {
        let req = RestoreRequest {
            home_dir: self.home.clone(),
            game_dir: self.game.clone(),
            skip_process_check: true,
            verify_game_files: true,
        };
        let start = Instant::now();
        let res = restore(&req, None);
        (res, start.elapsed().as_secs_f64())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Logical entry-by-entry RPF comparator (ignoring `fontpack-installer.json` timestamp).
pub fn compare_rpf_logical(left_path: &Path, right_path: &Path) -> Vec<String> {
    let keys = Arc::new(NgKeys::from_container(REAL_CONTAINER).unwrap());
    let left = Archive::open(left_path, Arc::clone(&keys)).unwrap();
    let right = Archive::open(right_path, keys).unwrap();
    let left_map: BTreeMap<String, _> = left
        .entries()
        .filter(|e| {
            !matches!(e.entry().kind(), rage::rpf::EntryKind::Directory { .. })
                && e.nested().is_none()
        })
        .map(|e| (e.entry().path().to_owned(), e))
        .collect();
    let right_map: BTreeMap<String, _> = right
        .entries()
        .filter(|e| {
            !matches!(e.entry().kind(), rage::rpf::EntryKind::Directory { .. })
                && e.nested().is_none()
        })
        .map(|e| (e.entry().path().to_owned(), e))
        .collect();

    let mut diffs = Vec::new();
    for (path, l_entry) in &left_map {
        let Some(r_entry) = right_map.get(path) else {
            diffs.push(format!("missing in right: {path}"));
            continue;
        };
        if path.eq_ignore_ascii_case("fontpack-installer.json") {
            if let Some(diff) = compare_marker_entry(*l_entry, *r_entry) {
                diffs.push(diff);
            }
            continue;
        }
        if !l_entry.stored_eq(*r_entry).unwrap() {
            let (lb, rb) = (
                l_entry.read_logical().unwrap(),
                r_entry.read_logical().unwrap(),
            );
            if lb != rb {
                diffs.push(format!(
                    "logical diff at {path}: {} vs {} bytes",
                    lb.len(),
                    rb.len()
                ));
            }
        }
    }
    for path in right_map.keys() {
        if !left_map.contains_key(path) {
            diffs.push(format!("extra in right: {path}"));
        }
    }
    diffs
}

fn compare_marker_entry(l: rage::rpf::EntryRef<'_>, r: rage::rpf::EntryRef<'_>) -> Option<String> {
    let mut lj: Value = serde_json::from_slice(&l.read().unwrap()).unwrap();
    let mut rj: Value = serde_json::from_slice(&r.read().unwrap()).unwrap();
    if let Some(o) = lj.as_object_mut() {
        o.remove("time");
    }
    if let Some(o) = rj.as_object_mut() {
        o.remove("time");
    }
    (lj != rj).then(|| format!("marker diff: {lj} vs {rj}"))
}

pub fn add_synthetic_root_kit(kits_dir: &Path) {
    let dir = kits_dir.join("test-root-kit");
    fs::create_dir_all(dir.join("tree/sub")).unwrap();
    fs::write(dir.join("existing_new.ini"), b"kit-replaced-existing").unwrap();
    fs::write(dir.join("tree/sub/keep.cfg"), b"default-keep-cfg").unwrap();
    fs::write(dir.join("tree/sub/remove_me.txt"), b"temp-root-file").unwrap();
    let kit_json = json!({
        "id": "test-root-kit",
        "name": { "zh-CN": "根目录测试包" },
        "version": 1,
        "minInstaller": "1.0.0",
        "config": {
            "rootFiles": {
                "existing_root.ini": "kit:existing_new.ini"
            },
            "rootTrees": [
                { "from": "kit:tree", "keep": ["sub/keep.cfg"] }
            ]
        }
    });
    fs::write(
        dir.join("kit.json"),
        serde_json::to_vec_pretty(&kit_json).unwrap(),
    )
    .unwrap();
}

pub fn build_test_gtakit(path: &Path, id: &str, is_patch: bool) {
    let mut writer = ZipWriter::create(path).unwrap();
    let kit_json = serde_json::to_vec_pretty(&json!({
        "id": id,
        "name": { "zh-CN": "导入测试包" },
        "version": 1,
        "minInstaller": "1.0.0",
        "patch": is_patch,
        "config": {
            "rootFiles": {
                "patch_marker.txt": "kit:data/marker.txt"
            }
        }
    }))
    .unwrap();
    writer
        .write_entry("kit.json", CompressionMethod::Deflate, &kit_json)
        .unwrap();
    writer
        .write_entry(
            "data/marker.txt",
            CompressionMethod::Stored,
            b"gtakit-imported-payload-v1",
        )
        .unwrap();
    writer.finish().unwrap();
}

pub fn sha256(path: &Path) -> String {
    hash_file_sha256(path, None).unwrap()
}

pub fn verify_rpf_cache_parity(
    node_cache_path: &Path,
    rust_cache_path: &Path,
    vanilla_cache_path: &Path,
    rust_update_path: &Path,
    rust_update2_path: Option<&Path>,
) {
    let node_bytes = fs::read(node_cache_path).unwrap();
    let rust_bytes = fs::read(rust_cache_path).unwrap();
    assert!(rage::cache::verify_checksum(&node_bytes).unwrap());
    assert!(rage::cache::verify_checksum(&rust_bytes).unwrap());
    let node_cache = rage::cache::Cache::parse(&node_bytes).unwrap();
    let rust_cache = rage::cache::Cache::parse(&rust_bytes).unwrap();
    assert_eq!(node_cache.chunks().len(), rust_cache.chunks().len());

    // Confirm Rust's rpf.cache matches rebuilding directly from vanilla cache + game archives.
    let keys = Arc::new(NgKeys::from_container(REAL_CONTAINER).unwrap());
    let mut rebuilt = rage::cache::Cache::parse(&fs::read(vanilla_cache_path).unwrap()).unwrap();
    let upd = Archive::open(rust_update_path, Arc::clone(&keys)).unwrap();
    rebuilt.replace_archive(&upd).unwrap();
    if let Some(u2) = rust_update2_path {
        let upd2 = Archive::open(u2, keys).unwrap();
        rebuilt.replace_archive(&upd2).unwrap();
    }
    assert_eq!(rebuilt.encode().unwrap(), rust_bytes);
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}
