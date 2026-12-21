//! Whole-install input/output fingerprinting for `unchanged` skip detection (`installInputs191`/`installOutputs191`).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use engine::{
    baseline::{FileIdentity, VANILLA_ASSETS},
    kit::Kit,
};
use features::RootFileEntry;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::root::join_safe_rel;
use crate::{game::GAME_EXE_NAME, state::InstallerState};

/// Reuse cache format version matching Node `installReuseVersion191`.
pub const INSTALL_REUSE_VERSION: u32 = 4;

/// Default product version included in the install inputs fingerprint.
pub const DEFAULT_PRODUCT_VERSION: &str = "1.5.0";

/// Computes a deterministic SHA-256 fingerprint of all install inputs (`installInputs191`).
#[allow(clippy::too_many_arguments)]
pub fn compute_inputs_key(
    product_version: &str,
    merged_config: &Map<String, Value>,
    kits: &[Kit],
    params: &BTreeMap<String, Value>,
    root_entries: &[RootFileEntry],
    home_dir: &Path,
    game_dir: &Path,
    backup_dir: &Path,
) -> String {
    let mut paths = BTreeSet::new();
    paths.insert(game_dir.join(GAME_EXE_NAME));
    for asset in VANILLA_ASSETS {
        paths.insert(backup_dir.join(asset.name));
    }
    collect_game_rpfs(game_dir, &mut paths);
    collect_value_paths(&Value::Object(merged_config.clone()), &mut paths);
    for entry in root_entries {
        paths.insert(entry.from.clone());
    }
    if kits.iter().any(|k| k.id == "base-custom") || params.contains_key("fontCustom") {
        let fonts_dir = home_dir.join("fonts");
        if fonts_dir.is_dir() {
            walk_dir_files(&fonts_dir, &mut paths);
        }
    }
    let stamps: Vec<(String, String)> = paths
        .into_iter()
        .map(|p| {
            let key = FileIdentity::from_path(&p)
                .ok()
                .flatten()
                .map_or_else(|| "missing".into(), FileIdentity::to_stamp_string);
            (p.to_string_lossy().into_owned(), key)
        })
        .collect();
    let kit_summary: Vec<(&str, u64)> = kits.iter().map(|k| (k.id.as_str(), k.version)).collect();
    let payload = json!({
        "v": INSTALL_REUSE_VERSION,
        "product": product_version,
        "kits": kit_summary,
        "params": params,
        "config": merged_config,
        "inputs": stamps,
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    digest.iter().fold(String::with_capacity(64), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn collect_game_rpfs(game_dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = fs::read_dir(game_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("rpf"))
        {
            out.insert(path);
        }
    }
}

/// Computes `FileIdentity` stamps for every expected output file in `game_dir` (`installOutputs191`).
/// Returns `None` if any expected output file does not exist or cannot be stat'd.
pub fn compute_outputs_stamps(
    game_dir: &Path,
    root_entries: &[RootFileEntry],
) -> Option<Vec<String>> {
    let mut files = Vec::with_capacity(VANILLA_ASSETS.len() + root_entries.len());
    for asset in VANILLA_ASSETS {
        files.push(asset.game_path(game_dir));
    }
    for entry in root_entries {
        files.push(join_safe_rel(game_dir, &entry.to).ok()?);
    }
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        out.push(FileIdentity::from_path(&file).ok()??.to_stamp_string());
    }
    Some(out)
}

/// Checks whether the current game directory already matches the last committed install cache.
#[must_use]
pub fn is_install_unchanged(
    state: &InstallerState,
    inputs_key: &str,
    current_outputs: Option<&[String]>,
) -> bool {
    let (Some(cache), Some(outputs)) = (&state.install_cache, current_outputs) else {
        return false;
    };
    cache.inputs_key == inputs_key && cache.outputs.as_slice() == outputs
}

fn collect_value_paths(value: &Value, out: &mut BTreeSet<PathBuf>) {
    match value {
        Value::String(s) => {
            let p = Path::new(s);
            if p.is_absolute() && s.len() > 2 && p.exists() {
                if p.is_dir() {
                    walk_dir_files(p, out);
                } else {
                    out.insert(p.to_path_buf());
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_value_paths(item, out);
            }
        }
        Value::Object(map) => {
            for child in map.values() {
                collect_value_paths(child, out);
            }
        }
        _ => {}
    }
}

fn walk_dir_files(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_dir_files(&path, out);
        } else if path.is_file() {
            out.insert(path);
        }
    }
}
