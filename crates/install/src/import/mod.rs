//! `.gtakit` package inspection, atomic staged import, and one-shot `patch=true` apply (`on`/`ra`).

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File},
    io::BufWriter,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use engine::kit::{self, Kit, Locale};
use rage::zip::{CompressionMethod, ZipEntry, ZipReader};
use serde_json::Value;

mod inspect;

pub use inspect::{GtakitPreview, inspect_gtakit};

use inspect::{
    check_against_installed, find_existing_kit_dir, inspect_summary, validate_gtakit_entry_name,
};

use crate::{
    catalog,
    error::InstallError,
    license::check_package,
    state::load_state,
    transaction::{InstallOutcome, InstallProgress, InstallRequest, install},
};

/// Threshold above which stored `.gtakit` entries report intra-entry chunk progress (64 MiB).
pub const LARGE_STORED_THRESHOLD: u64 = 64 * 1024 * 1024;
const PROGRESS_STEP_BYTES: u64 = 4 * 1024 * 1024;

/// Progress event emitted while extracting a `.gtakit` archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportProgress {
    pub entry: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// Result of importing a regular `.gtakit` into `kits/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    pub id: String,
    pub version: u64,
    pub destination: PathBuf,
    pub replaced: bool,
}

/// Request payload for applying a `patch=true` `.gtakit` directly onto the current installation.
#[derive(Debug, Clone)]
pub struct PatchImportRequest {
    pub home_dir: PathBuf,
    pub game_dir: PathBuf,
    pub gtakit_path: PathBuf,
    pub locale: Locale,
    pub vanilla_dir: Option<PathBuf>,
    pub key_container: Option<PathBuf>,
    pub skip_process_check: bool,
}

/// Result of applying a one-shot `patch=true` `.gtakit`.
#[derive(Debug, Clone)]
pub struct PatchImportOutcome {
    pub kit_id: String,
    pub install: InstallOutcome,
}

/// Atomically imports a `.gtakit` archive into `kits_dir` via `<target>.importing` (`ra` in Node).
pub fn import_gtakit(
    gtakit_path: &Path,
    kits_dir: &Path,
    locale: Locale,
    on_progress: Option<&dyn Fn(ImportProgress)>,
) -> Result<ImportOutcome, InstallError> {
    let mut reader = ZipReader::open(gtakit_path)?;
    let summary = inspect_summary(&mut reader, gtakit_path, locale)?;
    check_against_installed(kits_dir, &summary.kit)?;
    let (id, version, total_bytes) = (summary.kit.id, summary.kit.version, summary.total_bytes);
    fs::create_dir_all(kits_dir).map_err(|s| io_err(kits_dir, s))?;
    let existing = find_existing_kit_dir(kits_dir, &id)?;
    let replaced = existing.is_some();
    let dest = existing.unwrap_or_else(|| kits_dir.join(&id));
    let stage = append_importing_suffix(&dest);

    let _ = fs::remove_dir_all(&stage);
    if let Err(err) = extract_staged(&mut reader, &stage, total_bytes, on_progress) {
        let _ = fs::remove_dir_all(&stage);
        return Err(err);
    }

    if dest.exists() {
        fs::remove_dir_all(&dest).map_err(|s| cleanup_err(&stage, &dest, s))?;
    }
    fs::rename(&stage, &dest).map_err(|s| cleanup_err(&stage, &dest, s))?;
    Ok(ImportOutcome {
        id,
        version,
        destination: dest,
        replaced,
    })
}

fn cleanup_err(stage: &Path, dest: &Path, source: std::io::Error) -> InstallError {
    let _ = fs::remove_dir_all(stage);
    io_err(dest, source)
}

/// Extracts a `patch=true` `.gtakit` into a temporary directory, composes it on top of the
/// currently installed kits and saved params, commits, and cleans up the temporary directory.
pub fn apply_gtakit_patch(
    req: &PatchImportRequest,
    on_import: Option<&dyn Fn(ImportProgress)>,
    on_install: Option<&dyn Fn(InstallProgress)>,
) -> Result<PatchImportOutcome, InstallError> {
    crate::transaction::check_game_not_running(req.skip_process_check)?;
    let mut reader = ZipReader::open(&req.gtakit_path)?;
    let summary = inspect_summary(&mut reader, &req.gtakit_path, req.locale)?;
    let (id, total_bytes) = (summary.kit.id, summary.total_bytes);
    check_package(&req.home_dir, &id)?;

    let temp_dir = create_patch_temp_dir(&req.home_dir)?;
    let result = (|| -> Result<PatchImportOutcome, InstallError> {
        extract_staged(&mut reader, &temp_dir, total_bytes, on_import)?;
        let patch_kit = kit::load_kit_from_dir(&temp_dir, Some(catalog::kit_text()))?;
        let outcome = run_patch_install(req, patch_kit, on_install)?;
        Ok(PatchImportOutcome {
            kit_id: id,
            install: outcome,
        })
    })();
    let _ = fs::remove_dir_all(&temp_dir);
    result
}

fn run_patch_install(
    req: &PatchImportRequest,
    patch_kit: Kit,
    on_install: Option<&dyn Fn(InstallProgress)>,
) -> Result<InstallOutcome, InstallError> {
    let backup_dir = req.home_dir.join("backup");
    let state = load_state(&backup_dir);
    let installed_set: BTreeSet<&str> = state.installed.iter().map(String::as_str).collect();
    let has_font = installed_set.contains("base") || installed_set.contains("base-gta6");
    let kits_dir = req.home_dir.join("kits");
    let catalog = if kits_dir.is_dir() {
        catalog::load_kits(&kits_dir)?
    } else {
        Vec::new()
    };

    let mut kit_ids: Vec<String> = catalog
        .iter()
        .filter(|k| (k.required && !has_font) || installed_set.contains(k.id.as_str()))
        .map(|k| k.id.clone())
        .collect();
    if !kit_ids.contains(&patch_kit.id) {
        kit_ids.push(patch_kit.id.clone());
    }
    let params: BTreeMap<String, Value> = state
        .params
        .into_iter()
        .filter(|(_, v)| v.is_number() || v.is_array())
        .collect();

    let install_req = InstallRequest {
        home_dir: req.home_dir.clone(),
        game_dir: req.game_dir.clone(),
        kit_ids,
        extra_kits: vec![patch_kit],
        params,
        locale: req.locale,
        vanilla_dir: req.vanilla_dir.clone(),
        key_container: req.key_container.clone(),
        product_version: None,
        skip_process_check: req.skip_process_check,
        verify_game_files: crate::load_settings(&req.home_dir).1,
        crash_point: None,
    };
    install(&install_req, on_install)
}

fn extract_staged(
    reader: &mut ZipReader<File>,
    stage: &Path,
    total_bytes: u64,
    on_progress: Option<&dyn Fn(ImportProgress)>,
) -> Result<(), InstallError> {
    fs::create_dir_all(stage).map_err(|source| io_err(stage, source))?;
    let canonical_stage = stage
        .canonicalize()
        .map_err(|source| io_err(stage, source))?;
    let entries: Vec<ZipEntry> = reader.entries().to_vec();
    let mut done_bytes = 0u64;
    for entry in &entries {
        if entry.is_dir() {
            continue;
        }
        extract_single_entry(
            reader,
            &canonical_stage,
            entry,
            &mut done_bytes,
            total_bytes,
            on_progress,
        )?;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64);
    let marker = stage.join(kit::IMPORTED_FILE);
    fs::write(&marker, now.to_string()).map_err(|source| io_err(&marker, source))
}

fn extract_single_entry(
    reader: &mut ZipReader<File>,
    canonical_stage: &Path,
    entry: &ZipEntry,
    done_bytes: &mut u64,
    total_bytes: u64,
    on_progress: Option<&dyn Fn(ImportProgress)>,
) -> Result<(), InstallError> {
    let target = resolve_inside_stage(canonical_stage, &entry.name)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|source| io_err(parent, source))?;
    }
    let file = File::create(&target).map_err(|source| io_err(&target, source))?;
    let mut writer = BufWriter::with_capacity(256 * 1024, file);
    let large_stored = entry.method == CompressionMethod::Stored
        && entry.uncompressed_size >= LARGE_STORED_THRESHOLD;
    let base_done = *done_bytes;
    let mut entry_done = 0u64;
    let mut next_report = PROGRESS_STEP_BYTES;
    reader.extract_to_with_progress(entry, &mut writer, |delta| {
        entry_done += delta;
        if large_stored && entry_done >= next_report {
            next_report = entry_done.saturating_add(PROGRESS_STEP_BYTES);
            emit_import(
                on_progress,
                &entry.name,
                base_done + entry_done,
                total_bytes,
            );
        }
    })?;
    *done_bytes = base_done.saturating_add(entry.uncompressed_size);
    emit_import(on_progress, &entry.name, *done_bytes, total_bytes);
    Ok(())
}

fn io_err(path: &Path, source: std::io::Error) -> InstallError {
    InstallError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn emit_import(cb: Option<&dyn Fn(ImportProgress)>, entry: &str, done: u64, total: u64) {
    if let Some(cb) = cb {
        cb(ImportProgress {
            entry: entry.to_owned(),
            done_bytes: done,
            total_bytes: total,
        });
    }
}

fn resolve_inside_stage(canonical_stage: &Path, name: &str) -> Result<PathBuf, InstallError> {
    validate_gtakit_entry_name(name)?;
    let target = name.split('/').filter(|s| !s.is_empty()).fold(
        canonical_stage.to_path_buf(),
        |mut acc, s| {
            acc.push(s);
            acc
        },
    );
    if !target.starts_with(canonical_stage) || target == canonical_stage {
        return Err(InstallError::UnsafePath(format!(
            "kit 文件里有不安全的路径：{name}"
        )));
    }
    Ok(target)
}

fn append_importing_suffix(path: &Path) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(".importing");
    PathBuf::from(os)
}

fn create_patch_temp_dir(home_dir: &Path) -> Result<PathBuf, InstallError> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = home_dir.join(format!(".patch-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|s| io_err(&dir, s))?;
    Ok(dir)
}
