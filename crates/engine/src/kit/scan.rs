use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{error::KitError, locale::KitTextTable, model::Kit, parse::parse_kit_json};

/// Recursively scans `kits_dir`, registers directories containing `kit.json` without descending
/// further into them, sorts by `order`, and validates kit/parameter id uniqueness (`Mt`/`registry191`).
pub fn scan_kits_dir(
    kits_dir: &Path,
    kit_text: Option<&KitTextTable>,
) -> Result<Vec<Kit>, KitError> {
    if !kits_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut kit_dirs = Vec::new();
    collect_kit_dirs(kits_dir, &mut kit_dirs)?;

    let custom = kits_dir.join("custom");
    let mut drafts = Vec::new();
    let mut kits = Vec::with_capacity(kit_dirs.len());
    for dir in kit_dirs {
        if dir.parent() == Some(custom.as_path()) {
            if let Ok(kit) = load_kit_from_dir(&dir, kit_text)
                && dir.file_name().and_then(|id| id.to_str()) == Some(&kit.id)
            {
                drafts.push(kit);
            }
        } else {
            kits.push(load_kit_from_dir(&dir, kit_text)?);
        }
    }
    validate_registry(&kits)?;
    for draft in drafts {
        kits.push(draft);
        if validate_registry(&kits).is_err() {
            kits.pop();
        }
    }
    // Stable on purpose: kits with the same order keep the directory order, as in Node.
    kits.sort_by(|a, b| a.order.total_cmp(&b.order));
    Ok(kits)
}

/// Loads a single kit from a directory containing `kit.json`.
pub fn load_kit_from_dir(dir: &Path, kit_text: Option<&KitTextTable>) -> Result<Kit, KitError> {
    let file = dir.join("kit.json");
    let content = fs::read_to_string(&file).map_err(|source| KitError::Io {
        path: file.clone(),
        source,
    })?;
    let trimmed = content.strip_prefix('\u{feff}').unwrap_or(&content);
    let raw: Value =
        serde_json::from_str(trimmed).map_err(|source| KitError::Json { path: file, source })?;
    parse_kit_json(raw, dir.to_path_buf(), kit_text)
}

/// Validates that kit ids and global parameter ids are unique across the registry (`registry191`).
pub fn validate_registry(kits: &[Kit]) -> Result<(), KitError> {
    let mut kit_ids = BTreeSet::new();
    let mut param_ids = BTreeSet::new();
    for kit in kits {
        if !kit_ids.insert(kit.id.as_str()) {
            return Err(KitError::DuplicateKitId(kit.id.clone()));
        }
        for param in &kit.params {
            if !param_ids.insert(param.id.as_str()) {
                return Err(KitError::DuplicateParamId(param.id.clone()));
            }
        }
    }
    Ok(())
}

fn collect_kit_dirs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), KitError> {
    let mut subdirs = Vec::new();
    let entries = fs::read_dir(dir).map_err(|source| KitError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| KitError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let file_type = entry.file_type().map_err(|source| KitError::Io {
            path: entry.path(),
            source,
        })?;
        if file_type.is_dir() {
            subdirs.push(entry.path());
        }
    }
    subdirs.sort();
    for sub in subdirs {
        if sub.join("kit.json").is_file() {
            out.push(sub);
        } else {
            collect_kit_dirs(&sub, out)?;
        }
    }
    Ok(())
}
