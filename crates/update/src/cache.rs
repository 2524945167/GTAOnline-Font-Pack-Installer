use std::{collections::BTreeMap, fs, path::Path, time::UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{
    download::{PlannedFile, UpdatePlan},
    error::UpdateError,
    manifest::{Manifest, resolve_home_path, resolve_target_path, sha256_file},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedHash {
    key: String,
    sha: String,
}

/// Diffs `manifest` against local files using `.update/hashes.json` (`size|floor(mtimeMs)` cache).
pub(crate) fn build_update_plan(
    home: &Path,
    gui_exe: Option<&Path>,
    stage: &Path,
    hash_file: &Path,
    manifest: &Manifest,
) -> Result<UpdatePlan, UpdateError> {
    let mut cache = load_hash_cache(hash_file);
    let mut need = Vec::new();

    for file in &manifest.files {
        let Some(dest) = resolve_target_path(home, gui_exe, file)? else {
            continue;
        };
        if matches_local_file(&dest, file.size, &file.sha256, &mut cache) {
            continue;
        }
        need.push(PlannedFile {
            file: file.clone(),
            dest,
        });
    }
    save_hash_cache(stage, hash_file, &cache);

    let mut remove = Vec::new();
    for rel in &manifest.remove {
        let target = resolve_home_path(home, rel)?;
        if target.exists() {
            remove.push(target);
        }
    }
    Ok(UpdatePlan {
        version: manifest.version.clone(),
        need,
        remove,
    })
}

fn matches_local_file(
    dest: &Path,
    expected_size: u64,
    expected_sha: &str,
    cache: &mut BTreeMap<String, CachedHash>,
) -> bool {
    let Ok(meta) = fs::metadata(dest) else {
        return false;
    };
    if !meta.is_file() || meta.len() != expected_size {
        return false;
    }
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    let key = format!("{expected_size}|{mtime_ms}");
    let dest_key = dest.to_string_lossy().into_owned();

    if let Some(entry) = cache.get(&dest_key)
        && entry.key == key
    {
        return entry.sha == expected_sha;
    }
    let Ok(sha) = sha256_file(dest) else {
        return false;
    };
    cache.insert(
        dest_key,
        CachedHash {
            key,
            sha: sha.clone(),
        },
    );
    sha == expected_sha
}

fn load_hash_cache(path: &Path) -> BTreeMap<String, CachedHash> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_hash_cache(stage: &Path, path: &Path, cache: &BTreeMap<String, CachedHash>) {
    if fs::create_dir_all(stage).is_ok()
        && let Ok(text) = serde_json::to_string(cache)
    {
        let _ = fs::write(path, text);
    }
}
