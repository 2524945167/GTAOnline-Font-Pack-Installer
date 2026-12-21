//! End-to-end installation transaction (`Tf` in Node): process check, journal recovery,
//! `unchanged` fast path, baseline verification, incremental compose, and commit handoff.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
    time::Instant,
};

use engine::{
    compose::{
        ComposeTimings, InstallComposeOptions, InstallComposeOutput, Originals, compose_for_install,
    },
    kit::{self, Kit},
};
use features::RootFileEntry;
use rage::rpf::CrashPoint;
use serde_json::Value;

use super::{
    check_game_not_running,
    commit::{
        build_update_reuse, build_update2_reuse, commit_install, create_work_dir, discard_work_dir,
        emit, env_crash_point, file_identity_string, load_keys,
    },
    external::load_external,
    journal::recover_incremental,
    reuse::{
        DEFAULT_PRODUCT_VERSION, compute_inputs_key, compute_outputs_stamps, is_install_unchanged,
    },
    timings::{TransactionTimings, elapsed_ms, measure},
};
use crate::{
    baseline::{BaselineInputs, ensure_vanilla_backups_timed},
    cache::DiskCache,
    error::InstallError,
    state::{InstallerState, load_state, save_state},
};

mod types;

pub use types::{InstallOutcome, InstallProgress, InstallRequest};

struct PreparedInstall {
    prepared: Vec<Kit>,
    merged_cfg: serde_json::Map<String, Value>,
    merged_params: BTreeMap<String, Value>,
    root_entries: Vec<RootFileEntry>,
}

/// Runs a complete install transaction (`Tf` + `sf`) with journal recovery, reuse cache, and commit.
pub fn install(
    req: &InstallRequest,
    on_progress: Option<&dyn Fn(InstallProgress)>,
) -> Result<InstallOutcome, InstallError> {
    let mut timings = TransactionTimings::default();
    let t = Instant::now();
    emit(on_progress, "check", "检查游戏进程与上次写入状态", Some(5));
    check_game_not_running(req.skip_process_check)?;
    let backup_dir = req.home_dir.join("backup");
    let recovered = recover_incremental(&backup_dir)?;

    timings.process_and_recovery_ms = elapsed_ms(t);
    let t = Instant::now();
    let mut state = load_state(&backup_dir);
    let prep = prepare_install(req, &state)?;
    let ver = req
        .product_version
        .as_deref()
        .unwrap_or(DEFAULT_PRODUCT_VERSION);

    timings.prepare_ms = elapsed_ms(t);
    let t = Instant::now();
    if state.install_cache.is_some() && is_unchanged_install(&state, ver, &prep, req, &backup_dir) {
        timings.reuse_check_ms = elapsed_ms(t);
        return finish_unchanged(
            &backup_dir,
            &mut state,
            prep,
            recovered,
            on_progress,
            timings,
        );
    }

    timings.reuse_check_ms = elapsed_ms(t);
    emit(on_progress, "backup", "校验原版备份", Some(15));
    let baseline = ensure_vanilla_backups_timed(
        &req.game_dir,
        &backup_dir,
        req.vanilla_dir.as_deref(),
        &mut state,
        req.verify_game_files,
        &mut timings.baseline,
    )?;
    state.game_dir = Some(req.game_dir.to_string_lossy().into_owned());
    let t = Instant::now();
    let inputs_key = inputs_key_for(ver, &prep, req, &backup_dir);
    timings.reuse_check_ms += elapsed_ms(t);
    compose_and_commit(
        req,
        &backup_dir,
        &mut state,
        &baseline,
        prep,
        inputs_key,
        recovered,
        on_progress,
        timings,
    )
}

fn prepare_install(
    req: &InstallRequest,
    state: &InstallerState,
) -> Result<PreparedInstall, InstallError> {
    let mut merged_params = state.params.clone();
    merged_params.extend(req.params.clone());
    let prepared = select_and_prepare_kits(req, &merged_params)?;
    let merged_cfg = kit::merge_and_validate(&prepared, req.locale)?.into_config()?;
    let root_entries = features::collect_root_entries(&prepared)?;
    Ok(PreparedInstall {
        prepared,
        merged_cfg,
        merged_params,
        root_entries,
    })
}

fn inputs_key_for(
    ver: &str,
    prep: &PreparedInstall,
    req: &InstallRequest,
    backup_dir: &Path,
) -> String {
    compute_inputs_key(
        &if req.verify_game_files {
            ver.to_owned()
        } else {
            format!("{ver}|keep-external")
        },
        &prep.merged_cfg,
        &prep.prepared,
        &prep.merged_params,
        &prep.root_entries,
        &req.home_dir,
        &req.game_dir,
        backup_dir,
    )
}

fn is_unchanged_install(
    state: &InstallerState,
    ver: &str,
    prep: &PreparedInstall,
    req: &InstallRequest,
    backup_dir: &Path,
) -> bool {
    let key = inputs_key_for(ver, prep, req, backup_dir);
    let cur = compute_outputs_stamps(&req.game_dir, &prep.root_entries);
    if !super::targets::match_game(&req.game_dir, state) {
        return false;
    }
    is_install_unchanged(state, &key, cur.as_deref())
}

#[allow(clippy::too_many_arguments)]
fn compose_and_commit(
    req: &InstallRequest,
    backup_dir: &Path,
    state: &mut InstallerState,
    baseline: &BaselineInputs,
    mut prep: PreparedInstall,
    inputs_key: String,
    recovered_journal: bool,
    on_progress: Option<&dyn Fn(InstallProgress)>,
    mut timings: TransactionTimings,
) -> Result<InstallOutcome, InstallError> {
    let t = Instant::now();
    emit(on_progress, "compose", "合成归档文件", Some(35));
    let crash = req.crash_point.or_else(env_crash_point);
    let work_dir = create_work_dir(&req.home_dir)?;
    let backup_update_id = file_identity_string(&baseline.update_rpf)?;
    let disk_cache = Arc::new(DiskCache::new(backup_dir.join("cache")));
    timings.compose_setup_ms = elapsed_ms(t);
    let composed = run_compose(
        req,
        backup_dir,
        &work_dir,
        baseline,
        state,
        &prep.prepared,
        &mut prep.merged_params,
        &backup_update_id,
        Arc::clone(&disk_cache),
        crash,
        &mut timings,
    )
    .inspect_err(|_| discard_work_dir(&work_dir, crash.is_none().then_some(backup_dir)))?;
    emit(on_progress, "commit", "提交文件到游戏目录", Some(85));
    let res = commit_install(
        req,
        backup_dir,
        state,
        &prep.prepared,
        &prep.root_entries,
        prep.merged_params,
        inputs_key,
        backup_update_id,
        &composed,
        &mut timings.commit,
    );
    measure(&mut timings.cleanup_ms, || {
        discard_work_dir(&work_dir, None)
    });
    res?;
    Ok(build_outcome(
        composed,
        recovered_journal,
        prep.prepared,
        baseline,
        &disk_cache,
        on_progress,
        timings,
    ))
}

fn build_outcome(
    composed: InstallComposeOutput,
    recovered_journal: bool,
    prepared: Vec<Kit>,
    baseline: &BaselineInputs,
    disk_cache: &DiskCache,
    on_progress: Option<&dyn Fn(InstallProgress)>,
    mut transaction_timings: TransactionTimings,
) -> InstallOutcome {
    let cache_stats = measure(&mut transaction_timings.cleanup_ms, || {
        disk_cache.prune().unwrap_or_default()
    });
    emit(on_progress, "done", "安装完成", Some(100));
    InstallOutcome {
        unchanged: false,
        incremental: composed.update_incremental,
        incremental_fallback: composed.incremental_fallback,
        update2_reused: composed.update2_reused,
        update2_generated: composed.update2_generated,
        recovered_journal,
        installed_ids: prepared.into_iter().map(|k| k.id).collect(),
        warnings: baseline
            .warnings
            .iter()
            .cloned()
            .chain(composed.warnings)
            .collect(),
        readback_problems: composed
            .verification
            .into_iter()
            .map(|(name, verification)| (name, verification.problems.len()))
            .collect(),
        cache_stats,
        timings: composed.timings,
        transaction_timings,
    }
}

fn finish_unchanged(
    backup_dir: &Path,
    state: &mut InstallerState,
    prep: PreparedInstall,
    recovered_journal: bool,
    on_progress: Option<&dyn Fn(InstallProgress)>,
    mut timings: TransactionTimings,
) -> Result<InstallOutcome, InstallError> {
    if state.params != prep.merged_params {
        state.params = prep.merged_params;
        measure(&mut timings.commit.state_ms, || {
            save_state(backup_dir, state)
        })?;
    }
    let cache_stats = measure(&mut timings.cleanup_ms, || {
        DiskCache::new(backup_dir.join("cache"))
            .prune()
            .unwrap_or_default()
    });
    emit(on_progress, "done", "内容无变化，已跳过重复安装", Some(100));
    Ok(InstallOutcome {
        unchanged: true,
        incremental: false,
        incremental_fallback: None,
        update2_reused: false,
        update2_generated: false,
        recovered_journal,
        installed_ids: prep.prepared.into_iter().map(|k| k.id).collect(),
        warnings: Vec::new(),
        readback_problems: Vec::new(),
        cache_stats,
        timings: ComposeTimings::default(),
        transaction_timings: timings,
    })
}

fn select_and_prepare_kits(
    req: &InstallRequest,
    params: &BTreeMap<String, Value>,
) -> Result<Vec<Kit>, InstallError> {
    let kits_dir = req.home_dir.join("kits");
    let catalog = if kits_dir.is_dir() {
        crate::catalog::load_kits(&kits_dir)?
    } else {
        Vec::new()
    };
    let wanted: BTreeSet<&str> = req.kit_ids.iter().map(String::as_str).collect();
    for id in &req.kit_ids {
        let known =
            catalog.iter().any(|k| &k.id == id) || req.extra_kits.iter().any(|k| &k.id == id);
        if !known {
            return Err(kit::KitError::InvalidKitId(id.clone()).into());
        }
    }
    let mut selected: Vec<Kit> = catalog
        .into_iter()
        .filter(|k| wanted.contains(k.id.as_str()))
        .collect();
    for extra in &req.extra_kits {
        if !selected.iter().any(|k| k.id == extra.id) {
            selected.push(extra.clone());
        }
    }
    if selected.is_empty() {
        return Err(InstallError::InvalidRequest("未选择任何功能包".into()));
    }
    if crate::license::needs_session_lock(&req.home_dir) {
        selected.push(crate::license::session_lock_kit(&req.home_dir)?);
    }
    Ok(features::prepare_kits(&selected, params, req.locale)?)
}

#[allow(clippy::too_many_arguments)]
fn run_compose(
    req: &InstallRequest,
    backup_dir: &Path,
    work_dir: &Path,
    baseline: &BaselineInputs,
    state: &InstallerState,
    prepared: &[Kit],
    merged_params: &mut BTreeMap<String, Value>,
    backup_update_id: &str,
    disk_cache: Arc<DiskCache>,
    crash: Option<CrashPoint>,
    timings: &mut TransactionTimings,
) -> Result<InstallComposeOutput, InstallError> {
    let t = Instant::now();
    let keys = Arc::new(load_keys(&req.home_dir, req.key_container.as_deref())?);
    let originals = Originals {
        additional: super::targets::original_paths(req, backup_dir, state)?,
        update: baseline.update_rpf.clone(),
        update2: baseline.update2_rpf.clone(),
        cache: baseline.rpf_cache.clone(),
        common: baseline.common_rpf.clone(),
        keys,
        read_only: vec![req.home_dir.join("kits"), req.game_dir.clone()],
    };
    let options = InstallComposeOptions {
        update_reuse: Some(build_update_reuse(req, backup_dir, backup_update_id, crash)),
        update2_reuse: Some(build_update2_reuse(req, baseline, state)?),
        blob_cache: Some(disk_cache),
        allow_inside_readonly: true,
        external: load_external(req, baseline, state)?,
        additional_external: super::targets::external(req, backup_dir, state)?,
    };
    timings.compose_setup_ms += elapsed_ms(t);
    let scheduled = measure(&mut timings.font_schedule_ms, || {
        features::schedule_font_custom(
            &req.home_dir,
            prepared,
            merged_params,
            baseline.trusted_update,
        )
    })?;
    Ok(compose_for_install(
        features::full_registry(),
        prepared,
        merged_params,
        &originals,
        work_dir,
        scheduled,
        options,
    )?)
}
