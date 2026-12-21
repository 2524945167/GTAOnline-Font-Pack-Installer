#![allow(clippy::unwrap_used)]

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use devtools::{
    keys::KeySource,
    traffic::{Command, Options, generate},
};

/// Simplified Chinese names where the deployed data is stale: its RPFView export held DLC copies
/// of `global.gxt2` under `update.rpf/dlc_patch`, which the vanilla update.rpf does not have, so
/// the names the game shows come from `chinesesimp_rel.rpf` instead. `(id, generated, deployed)`.
const INTENDED_NAMES: [(&str, &str, &str); 4] = [
    ("drifthardy", "哈帝", "哈迪"),
    ("toros", "奔牛", "斗牛"),
    ("stingertt", "史汀格 TT", "义塔力 GTO 史汀格 TT"),
    ("jester5", "洛圣都车友会弄臣 RR", "弄臣 RR 宽体版"),
];

#[test]
fn generates_deployed_traffic_data() {
    let (Some(game), Some(vanilla), Some(expected), Some(liveries)) = (
        path("RUST_GAME"),
        path("RUST_VANILLA"),
        path("RUST_TRAFFIC_EXPECTED"),
        path("RUST_TRAFFIC_LIVERIES"),
    ) else {
        return;
    };
    let mounted_from = path("RUST_TRAFFIC_MOUNTED_FROM");
    let out = tempfile::tempdir().unwrap();
    let options = Options {
        game: &game,
        vanilla: &vanilla,
        out: out.path(),
        liveries: Some(&liveries),
        mounted_from: mounted_from.as_deref(),
        dispatch_rules: None,
    };
    generate(Command::All, &options, &KeySource::default()).unwrap();
    let mut want = files(&expected);
    let mut got = files(out.path());
    want.sort();
    got.sort();
    assert_eq!(got, want);
    let mismatches: Vec<_> = want
        .iter()
        .filter(|f| fs::read(expected.join(f)).unwrap() != generated(out.path(), f))
        .collect();
    assert!(mismatches.is_empty(), "文件内容不一致：{mismatches:?}");
}

fn generated(out: &Path, file: &Path) -> Vec<u8> {
    let bytes = fs::read(out.join(file)).unwrap();
    if file != Path::new("vehicles.json") {
        return bytes;
    }
    let mut text = String::from_utf8(bytes).unwrap();
    for (id, now, old) in INTENDED_NAMES {
        let start = text.find(&format!("\"id\":\"{id}\"")).unwrap();
        let name = format!("\"zh_CN\":\"{now}\"");
        let at = start + text[start..].find(&name).unwrap();
        text.replace_range(at..at + name.len(), &format!("\"zh_CN\":\"{old}\""));
    }
    text.into_bytes()
}

fn path(variable: &str) -> Option<PathBuf> {
    env::var_os(variable).map(PathBuf::from)
}

fn files(root: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    pending_files(root, Path::new(""), &mut result);
    result
}

fn pending_files(root: &Path, relative: &Path, result: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root.join(relative)).unwrap() {
        let entry = entry.unwrap();
        let path = relative.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            pending_files(root, &path, result);
        } else {
            result.push(path);
        }
    }
}
