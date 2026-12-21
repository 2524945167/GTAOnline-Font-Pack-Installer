//! Reads `kit.json` and the entry table of a `.gtakit` without extracting it (`on`/`Ht` in Node).

use std::{
    fs::File,
    path::{Path, PathBuf},
};

use engine::kit::{self, Kit, Locale};
use rage::zip::{ZipEntry, ZipReader};
use serde_json::Value;

use crate::{catalog, error::InstallError, license::check_package};

/// Metadata preview parsed from a `.gtakit` archive without extracting it (`on`).
#[derive(Debug, Clone, PartialEq)]
pub struct GtakitPreview {
    pub id: String,
    pub name: String,
    pub version: u64,
    pub is_patch: bool,
    pub replaces_existing: bool,
    pub entry_count: usize,
    pub total_bytes: u64,
    /// The packaged kit parsed like an installed one, with `dir` set to the archive path.
    pub kit: Kit,
    /// Version of the installed kit with the same id, if any.
    pub current_version: Option<u64>,
}

pub(super) struct Summary {
    pub kit: Kit,
    pub name: String,
    pub entry_count: usize,
    pub total_bytes: u64,
}

/// Inspects and validates a `.gtakit` archive (`on` in Node) without writing to disk.
/// With `kits_dir`, also rejects packages whose parameter ids clash with other installed kits:
/// Node accepted those and then failed to load its kit registry.
pub fn inspect_gtakit(
    path: &Path,
    kits_dir: Option<&Path>,
    locale: Locale,
) -> Result<GtakitPreview, InstallError> {
    let mut reader = ZipReader::open(path)?;
    let summary = inspect_summary(&mut reader, path, locale)?;
    let current = match kits_dir {
        Some(dir) => check_against_installed(dir, &summary.kit)?,
        None => None,
    };
    Ok(GtakitPreview {
        id: summary.kit.id.clone(),
        name: summary.name,
        version: summary.kit.version,
        is_patch: summary.kit.patch,
        replaces_existing: current.is_some(),
        entry_count: summary.entry_count,
        total_bytes: summary.total_bytes,
        current_version: current.map(|k| k.version),
        kit: summary.kit,
    })
}

/// Returns the installed kit with the same id and fails when the new kit would break the registry.
pub(super) fn check_against_installed(
    kits_dir: &Path,
    incoming: &Kit,
) -> Result<Option<Kit>, InstallError> {
    if let Some(home) = kits_dir.parent() {
        check_package(home, &incoming.id)?;
    }
    let mut kits = if kits_dir.is_dir() {
        catalog::load_kits(kits_dir)?
    } else {
        Vec::new()
    };
    let current = kits
        .iter()
        .position(|k| k.id == incoming.id)
        .map(|at| kits.remove(at));
    kits.push(incoming.clone());
    kit::validate_registry(&kits).map_err(|err| InstallError::InvalidGtakit(err.to_string()))?;
    Ok(current)
}

pub(super) fn inspect_summary(
    reader: &mut ZipReader<File>,
    archive_path: &Path,
    locale: Locale,
) -> Result<Summary, InstallError> {
    let entries: Vec<ZipEntry> = reader.entries().to_vec();
    for entry in &entries {
        validate_gtakit_entry_name(&entry.name)?;
    }
    if reader.find("kit.json").is_none() {
        return Err(InstallError::InvalidGtakit(
            "kit 文件里没有 kit.json".into(),
        ));
    }
    let kit_bytes = reader.read_entry("kit.json")?;
    let raw: Value = serde_json::from_slice(&kit_bytes).map_err(|source| InstallError::Json {
        path: archive_path.to_path_buf(),
        source,
    })?;
    let id = raw.get("id").and_then(Value::as_str).unwrap_or("");
    if !kit::is_valid_kit_id(id) {
        return Err(InstallError::InvalidGtakit(format!("kit id 不合法：{id}")));
    }
    let name = resolve_raw_name(&raw, id, locale);
    let kit = kit::parse_kit_json(raw, archive_path.to_path_buf(), Some(catalog::kit_text()))?;
    Ok(Summary {
        kit,
        name,
        entry_count: entries.len(),
        total_bytes: entries.iter().map(|e| e.uncompressed_size).sum(),
    })
}

pub(super) fn validate_gtakit_entry_name(name: &str) -> Result<(), InstallError> {
    let bad = name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.as_bytes().get(1) == Some(&b':')
        || name.split('/').any(|s| s == "..");
    if bad {
        return Err(InstallError::UnsafePath(format!(
            "kit 文件里有不安全的路径：{name}"
        )));
    }
    Ok(())
}

pub(super) fn find_existing_kit_dir(
    kits_dir: &Path,
    id: &str,
) -> Result<Option<PathBuf>, InstallError> {
    if !kits_dir.is_dir() {
        return Ok(None);
    }
    Ok(catalog::load_kits(kits_dir)?
        .into_iter()
        .find(|k| k.id == id)
        .map(|k| k.dir))
}

fn resolve_raw_name(raw: &Value, fallback_id: &str, locale: Locale) -> String {
    let key = match locale {
        Locale::ZhCn => "zh-CN",
        Locale::En => "en",
        Locale::Jp => "ja",
        Locale::Ko => "ko",
    };
    match raw.get("name") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Object(m)) => m
            .get(key)
            .or_else(|| m.get("zh-CN"))
            .or_else(|| m.get("en"))
            .and_then(Value::as_str)
            .unwrap_or(fallback_id)
            .to_owned(),
        _ => fallback_id.to_owned(),
    }
}
