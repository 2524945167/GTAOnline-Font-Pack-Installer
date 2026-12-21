//! Install-mode composition supporting in-place `update.rpf` incremental append and `update2.rpf` reuse.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use rage::{
    cache::Cache,
    crypto::NgKeys,
    rpf::{
        self, ArchiveSnapshot, BlobCache, ChangeSet, CrashPoint, JournalSnapshot, Verification,
        WriteOptions,
    },
};
use serde_json::Value;

mod external;
mod update;
mod update2;

pub use external::ExternalArchive;

use self::update::{readback_update, run_update_plan};
use self::update2::{Update2Emit, emit_update2_archive};
use super::{Error, MARKER, Originals, at, create_output, read_cache, run_workspace};
use crate::{
    kit::Kit,
    ops::{self, Registry},
    vfs::{ArchiveChanges, ArchiveInputs, Source},
};

/// Space reserved after the `update.rpf` TOC on full writes so future incremental updates fit in place.
pub const UPDATE_TOC_RESERVE: u32 = 256 * 1024;
/// Maximum size ratio (`end / full_size`) allowed before falling back to a full `update.rpf` rewrite.
pub const UPDATE_WASTE_LIMIT: f64 = 1.15;

pub type JournalWriter<'a> = Box<dyn FnOnce(&JournalSnapshot) -> Result<(), String> + 'a>;

pub struct UpdateReuseConfig<'a> {
    pub target_path: PathBuf,
    pub load_previous: Box<dyn FnOnce() -> Result<ArchiveSnapshot, String> + 'a>,
    pub waste_limit: f64,
    pub crash: Option<CrashPoint>,
    pub persist_journal: JournalWriter<'a>,
}

pub struct Update2ReuseConfig {
    pub target_path: PathBuf,
    pub backup_identity: String,
    pub saved_key: Option<String>,
    pub saved_stamp: Option<String>,
    pub target_stamp: Option<String>,
}

pub struct InstallComposeOptions<'a> {
    pub update_reuse: Option<UpdateReuseConfig<'a>>,
    pub update2_reuse: Option<Update2ReuseConfig>,
    pub blob_cache: Option<Arc<dyn BlobCache>>,
    pub allow_inside_readonly: bool,
    pub external: [Option<ExternalArchive>; 2],
    pub additional_external: BTreeMap<String, ExternalArchive>,
}

/// Per-phase millisecond timings captured during install-mode composition.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct ComposeTimings {
    pub open_ms: u64,
    pub ops_ms: u64,
    pub update_plan_ms: u64,
    pub update_write_ms: u64,
    pub update_verify_ms: u64,
    pub update2_ms: u64,
    pub cache_ms: u64,
}

pub struct InstallComposeOutput {
    pub archives: BTreeMap<String, super::TargetArchive>,
    pub additional_stamps: BTreeMap<String, String>,
    pub update: PathBuf,
    pub update_generated: bool,
    pub update2: PathBuf,
    pub cache: PathBuf,
    pub update_layout: Option<ArchiveSnapshot>,
    pub update_incremental: bool,
    pub update_incremental_size: Option<u64>,
    pub incremental_fallback: Option<String>,
    pub update2_key: Option<String>,
    pub update2_reused: bool,
    pub update2_generated: bool,
    pub timings: ComposeTimings,
    pub verification: Vec<(String, Verification)>,
    pub sources: BTreeMap<String, Vec<Source>>,
    pub provenance: [rpf::EntryProvenance; 2],
    pub warnings: Vec<String>,
    pub external_stamps: [Option<String>; 2],
}

/// Composes selected kits for an install transaction with optional incremental append and `update2.rpf` reuse.
pub fn compose_for_install(
    registry: Registry,
    kits: &[Kit],
    params: &BTreeMap<String, Value>,
    inputs: &Originals,
    destination: &Path,
    scheduled: Option<ops::Scheduled>,
    options: InstallComposeOptions<'_>,
) -> Result<InstallComposeOutput, Error> {
    let mut timings = ComposeTimings::default();
    let t0 = Instant::now();
    let originals = inputs.archive_inputs();
    timings.open_ms = t0.elapsed().as_millis() as u64;
    let t1 = Instant::now();
    let (marker, mut changes) =
        run_workspace(registry, kits, params, inputs, &originals, scheduled)?;
    let overlays = external::apply(&originals, &mut changes, &options.external, &inputs.keys)?;
    timings.ops_ms = t1.elapsed().as_millis() as u64;
    let cache = read_cache(&inputs.cache)?;
    let output = if options.allow_inside_readonly {
        at(destination, fs::create_dir_all(destination))?;
        destination.to_path_buf()
    } else {
        create_output(destination, inputs, kits)?
    };
    write_install_output(
        output, marker, &originals, changes, inputs, cache, options, overlays, timings,
    )
}

#[allow(clippy::too_many_arguments)]
fn write_install_output(
    output: PathBuf,
    marker: Vec<u8>,
    originals: &ArchiveInputs,
    changes: ArchiveChanges,
    inputs: &Originals,
    mut cache: Cache,
    options: InstallComposeOptions<'_>,
    overlays: [rpf::OverlayReport; 2],
    mut timings: ComposeTimings,
) -> Result<InstallComposeOutput, Error> {
    let update_dir = prepare_install_directory(&output, marker)?;
    let mut verification = Vec::new();
    let bc = options.blob_cache.as_deref();
    let [update_overlay, update2_overlay] = overlays;
    let mut warnings = external::warnings([&update_overlay, &update2_overlay], &options.external);
    warnings.extend(changes.notes.iter().cloned());
    let external_stamps = external::stamps(&options.external);
    let incremental_safe = external::can_append(options.external[0].as_ref(), &update_overlay);
    let upd = emit_update_archive(
        originals,
        &changes.archives,
        &update_dir,
        &inputs.keys,
        &mut cache,
        &mut verification,
        options.update_reuse.filter(|_| incremental_safe),
        update_overlay.preserved,
        bc,
        &mut timings,
    )?;
    let t_u2 = Instant::now();
    let upd2 = emit_update2_archive(
        originals,
        &changes.archives,
        &update_dir,
        &inputs.keys,
        &mut cache,
        &mut verification,
        options.update2_reuse,
        update2_overlay.preserved,
        bc,
    )?;
    timings.update2_ms = t_u2.elapsed().as_millis() as u64;
    finish_install_output(
        output,
        originals,
        changes,
        inputs,
        cache,
        options.additional_external,
        timings,
        verification,
        warnings,
        external_stamps,
        upd,
        upd2,
    )
}

#[allow(clippy::too_many_arguments)]
fn finish_install_output(
    output: PathBuf,
    originals: &ArchiveInputs,
    mut changes: ArchiveChanges,
    inputs: &Originals,
    mut cache: Cache,
    additional_external: BTreeMap<String, ExternalArchive>,
    mut timings: ComposeTimings,
    mut verification: Vec<(String, Verification)>,
    mut warnings: Vec<String>,
    external_stamps: [Option<String>; 2],
    upd: UpdateEmit,
    upd2: Update2Emit,
) -> Result<InstallComposeOutput, Error> {
    let extra_overlays = external::apply_additional(
        originals,
        &inputs.keys,
        &mut changes,
        &additional_external,
        &mut warnings,
    )?;
    let archives = super::targets::write_additional(
        &output,
        originals,
        &inputs.keys,
        &changes.archives,
        &extra_overlays,
        &mut cache,
        &mut verification,
    )?;
    let additional_stamps = additional_external
        .into_iter()
        .map(|(name, external)| (name, external.stamp))
        .collect();
    let t_cache = Instant::now();
    let cache_path = output.join("rpf.cache");
    at(&cache_path, fs::write(&cache_path, cache.encode()?))?;
    timings.cache_ms += t_cache.elapsed().as_millis() as u64;
    Ok(build_install_output(
        inputs,
        upd,
        upd2,
        cache_path,
        timings,
        verification,
        changes.sources,
        warnings,
        external_stamps,
        archives,
        additional_stamps,
    ))
}

fn prepare_install_directory(output: &Path, marker: Vec<u8>) -> Result<PathBuf, Error> {
    let marker_path = output.join(MARKER);
    at(&marker_path, fs::write(&marker_path, marker))?;
    let update_dir = output.join("mods/update");
    at(&update_dir, fs::create_dir_all(&update_dir))?;
    Ok(update_dir)
}

#[allow(clippy::too_many_arguments)]
fn build_install_output(
    inputs: &Originals,
    upd: UpdateEmit,
    upd2: Update2Emit,
    cache: PathBuf,
    timings: ComposeTimings,
    verification: Vec<(String, Verification)>,
    sources: BTreeMap<String, Vec<Source>>,
    warnings: Vec<String>,
    external_stamps: [Option<String>; 2],
    archives: BTreeMap<String, super::TargetArchive>,
    additional_stamps: BTreeMap<String, String>,
) -> InstallComposeOutput {
    InstallComposeOutput {
        archives,
        additional_stamps,
        update_generated: upd.path.is_some(),
        update: upd.path.unwrap_or_else(|| inputs.update.clone()),
        update2: upd2.path.unwrap_or_else(|| inputs.update2.clone()),
        cache,
        update_layout: upd.snapshot,
        update_incremental: upd.incremental,
        update_incremental_size: upd.incremental_size,
        incremental_fallback: upd.fallback,
        update2_key: upd2.key,
        update2_reused: upd2.reused,
        update2_generated: upd2.generated,
        timings,
        verification,
        sources,
        provenance: [upd.provenance, upd2.provenance],
        warnings,
        external_stamps,
    }
}

struct UpdateEmit {
    path: Option<PathBuf>,
    snapshot: Option<ArchiveSnapshot>,
    incremental: bool,
    incremental_size: Option<u64>,
    fallback: Option<String>,
    provenance: rpf::EntryProvenance,
}

#[allow(clippy::too_many_arguments)]
fn emit_update_archive(
    originals: &ArchiveInputs,
    changes: &BTreeMap<String, ChangeSet>,
    directory: &Path,
    keys: &Arc<NgKeys>,
    cache: &mut Cache,
    verification: &mut Vec<(String, Verification)>,
    reuse: Option<UpdateReuseConfig<'_>>,
    preserved: std::collections::BTreeSet<String>,
    blob_cache: Option<&dyn BlobCache>,
    timings: &mut ComposeTimings,
) -> Result<UpdateEmit, Error> {
    let Some(change_set) = changes.get("update.rpf") else {
        return Ok(UpdateEmit {
            path: None,
            snapshot: None,
            incremental: false,
            incremental_size: None,
            fallback: None,
            provenance: rpf::EntryProvenance::default(),
        });
    };
    let original = originals.open("update.rpf")?;
    let t_plan = Instant::now();
    let plan = original.plan_write_with_cache(
        change_set,
        WriteOptions {
            toc_reserve: UPDATE_TOC_RESERVE,
        },
        blob_cache,
    )?;
    timings.update_plan_ms = t_plan.elapsed().as_millis() as u64;
    let t_write = Instant::now();
    let dest = directory.join("update.rpf");
    let (written_path, snapshot, append, fallback) = match reuse {
        Some(cfg) => run_update_plan(&plan, &dest, cfg)?,
        None => (dest.clone(), plan.write_full(&dest)?, None, None),
    };
    timings.update_write_ms = t_write.elapsed().as_millis() as u64;
    let t_verify = Instant::now();
    let (reopened, report) =
        readback_update(original, change_set, keys, &written_path, append.as_ref())?;
    let provenance = change_set.entry_provenance(original, &reopened, preserved)?;
    timings.update_verify_ms = t_verify.elapsed().as_millis() as u64;
    let t_c = Instant::now();
    cache.replace_archive(&reopened)?;
    timings.cache_ms += t_c.elapsed().as_millis() as u64;
    verification.push(("update.rpf".into(), report));
    let incremental = append.is_some();
    let incremental_size = incremental.then_some(snapshot.size);
    Ok(UpdateEmit {
        path: Some(written_path),
        snapshot: Some(snapshot),
        incremental,
        incremental_size,
        fallback,
        provenance,
    })
}
