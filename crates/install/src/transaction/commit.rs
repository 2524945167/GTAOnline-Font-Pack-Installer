//! Atomic commit phase (`sf` in Node): verify staged outputs, sync root files, place archives,
//! journal/swap `rpf.cache`, persist `update-layout.json`, and save final `state.json`.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use engine::{
    baseline::{FileIdentity, FileStamp, VANILLA_ASSETS},
    compose::{InstallComposeOutput, UPDATE_WASTE_LIMIT, Update2ReuseConfig, UpdateReuseConfig},
    kit::Kit,
};
use features::RootFileEntry;
use rage::{crypto::NgKeys, rpf::CrashPoint};
use serde_json::Value;

use super::{
    external::{output_records, verify_staged_outputs},
    install::{InstallProgress, InstallRequest},
    journal::{
        finish_incremental, keep_rpf_cache, load_valid_update_layout, recover_incremental,
        remove_update_layout, save_update_layout, write_incremental_journal,
    },
    reuse::compute_outputs_stamps,
    root::{place_file, sync_root_files},
    timings::{CommitTimings, measure},
};
use crate::{
    baseline::BaselineInputs,
    error::InstallError,
    state::{GameAssetRecord, InstallCacheState, InstallerState, Update2CacheRecord, save_state},
};

/// Commits composed outputs to `req.game_dir` in the exact Node `sf` ordering.
#[allow(clippy::too_many_arguments)]
pub(super) fn commit_install(
    req: &InstallRequest,
    backup_dir: &Path,
    state: &mut InstallerState,
    prepared: &[Kit],
    root_entries: &[RootFileEntry],
    merged_params: BTreeMap<String, Value>,
    inputs_key: String,
    backup_update_id: String,
    composed: &InstallComposeOutput,
    timings: &mut CommitTimings,
) -> Result<(), InstallError> {
    let game_update = VANILLA_ASSETS[0].game_path(&req.game_dir);
    let game_update2 = VANILLA_ASSETS[1].game_path(&req.game_dir);
    let game_cache = VANILLA_ASSETS[2].game_path(&req.game_dir);

    measure(&mut timings.state_ms, || {
        prepare_commit(
            composed,
            backup_dir,
            &req.game_dir,
            [&game_update, &game_update2],
            state,
        )
    })?;
    measure(&mut timings.root_files_ms, || {
        sync_root_files(&req.game_dir, backup_dir, state, root_entries)
    })?;
    measure(&mut timings.state_ms, || save_state(backup_dir, state))?;
    measure(&mut timings.place_update_ms, || {
        commit_update(composed, &game_update, state)
    })?;
    measure(&mut timings.place_update2_ms, || {
        commit_update2(composed, backup_dir, &game_update2, state)
    })?;
    super::targets::commit(req, backup_dir, state, composed)?;
    let cache_vanilla = measure(&mut timings.place_cache_ms, || {
        commit_cache(composed, backup_dir, &game_cache)
    })?;
    if let Some(snap) = &composed.update_layout {
        measure(&mut timings.save_layout_ms, || {
            save_update_layout(backup_dir, backup_update_id, snap, &game_update)
        })?;
    }
    measure(&mut timings.state_ms, || {
        finalize_state(
            backup_dir,
            &req.game_dir,
            state,
            prepared,
            root_entries,
            merged_params,
            inputs_key,
            composed,
            cache_vanilla,
        )
    })
}

fn prepare_commit(
    composed: &InstallComposeOutput,
    backup_dir: &Path,
    game_dir: &Path,
    [game_update, game_update2]: [&Path; 2],
    state: &mut InstallerState,
) -> Result<(), InstallError> {
    verify_staged_outputs(composed, game_update, game_update2, state)?;
    state.pending_archives = output_records(
        backup_dir,
        game_dir,
        [&composed.update, &composed.update2],
        composed,
    )?;
    state.install_cache = None;
    super::targets::prepare(backup_dir, game_dir, state, composed)?;
    save_state(backup_dir, state)?;
    if !composed.update_incremental {
        remove_update_layout(backup_dir);
    }
    Ok(())
}

fn commit_cache(
    composed: &InstallComposeOutput,
    backup_dir: &Path,
    game_cache: &Path,
) -> Result<bool, InstallError> {
    if composed.update_incremental {
        keep_rpf_cache(backup_dir, game_cache)?;
    }
    let staged = fs::read(&composed.cache).map_err(|source| InstallError::Io {
        path: composed.cache.clone(),
        source,
    })?;
    let matches_original =
        fs::read(backup_dir.join("rpf.cache")).is_ok_and(|original| original == staged);
    if composed.update_generated
        || composed.update2_generated
        || !fs::read(game_cache).is_ok_and(|live| live == staged)
    {
        place_file(&composed.cache, game_cache, true)?;
    }
    if composed.update_incremental {
        finish_incremental(backup_dir);
    }
    Ok(matches_original)
}

fn commit_update(
    composed: &InstallComposeOutput,
    target: &Path,
    state: &InstallerState,
) -> Result<(), InstallError> {
    if composed.update_incremental {
        return Ok(());
    }
    if composed.update_generated {
        return place_file(&composed.update, target, true);
    }
    if state.game.get("update.rpf").is_none_or(|r| !r.vanilla) {
        place_file(&composed.update, target, false)?;
    }
    Ok(())
}

fn commit_update2(
    composed: &InstallComposeOutput,
    backup_dir: &Path,
    game_update2: &Path,
    state: &InstallerState,
) -> Result<(), InstallError> {
    if composed.update2_reused {
        return Ok(());
    }
    if composed.update2_generated {
        return place_file(&composed.update2, game_update2, true);
    }
    if state.game.get("update2.rpf").is_none_or(|r| !r.vanilla) {
        let backup_upd2 = backup_dir.join("update2.rpf");
        if !backup_upd2.is_file() {
            return Err(InstallError::BackupMissing("update2.rpf".into()));
        }
        place_file(&backup_upd2, game_update2, false)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn finalize_state(
    backup_dir: &Path,
    game_dir: &Path,
    state: &mut InstallerState,
    prepared: &[Kit],
    root_entries: &[RootFileEntry],
    merged_params: BTreeMap<String, Value>,
    inputs_key: String,
    composed: &InstallComposeOutput,
    cache_vanilla: bool,
) -> Result<(), InstallError> {
    let game_update = VANILLA_ASSETS[0].game_path(game_dir);
    let game_update2 = VANILLA_ASSETS[1].game_path(game_dir);
    let game_cache = VANILLA_ASSETS[2].game_path(game_dir);

    let upd_stamp = FileStamp::from_path(&game_update)?;
    let upd2_stamp = FileStamp::from_path(&game_update2)?;
    let cache_stamp = FileStamp::from_path(&game_cache)?;
    let upd2_vanilla = !(composed.update2_generated || composed.update2_reused)
        && state.base_is_vanilla("update2.rpf");

    state.game.insert(
        "update.rpf".into(),
        GameAssetRecord::from_stamp(
            upd_stamp,
            !composed.update_generated && state.base_is_vanilla("update.rpf"),
        ),
    );
    state.game.insert(
        "update2.rpf".into(),
        GameAssetRecord::from_stamp(upd2_stamp, upd2_vanilla),
    );
    state.game.insert(
        "rpf.cache".into(),
        GameAssetRecord::from_stamp(
            cache_stamp,
            cache_vanilla && state.base_is_vanilla("rpf.cache"),
        ),
    );
    state.installed = prepared.iter().map(|k| k.id.clone()).collect();
    state.installed_stamp = Some(upd_stamp);
    state.versions = prepared.iter().map(|k| (k.id.clone(), k.version)).collect();
    state.params = merged_params;

    let outputs = compute_outputs_stamps(game_dir, root_entries).unwrap_or_default();
    state.archives.extend(output_records(
        backup_dir,
        game_dir,
        [&game_update, &game_update2],
        composed,
    )?);
    state.pending_archives.clear();
    state.install_cache = Some(InstallCacheState {
        inputs_key,
        outputs,
        update2: update2_record(composed, &game_update2),
        extra: BTreeMap::new(),
    });
    save_state(backup_dir, state)
}

fn update2_record(
    composed: &InstallComposeOutput,
    game_update2: &Path,
) -> Option<Update2CacheRecord> {
    composed.update2_key.as_ref().and_then(|key| {
        FileIdentity::from_path(game_update2)
            .ok()
            .flatten()
            .map(|id| Update2CacheRecord {
                key: key.clone(),
                stamp: id.to_stamp_string(),
                extra: BTreeMap::new(),
            })
    })
}

pub(super) fn build_update_reuse(
    req: &InstallRequest,
    backup_dir: &Path,
    backup_update_id: &str,
    crash: Option<CrashPoint>,
) -> UpdateReuseConfig<'static> {
    let game_update = VANILLA_ASSETS[0].game_path(&req.game_dir);
    let layout_dir = backup_dir.to_path_buf();
    let layout_target = game_update.clone();
    let backup_update_id = backup_update_id.to_owned();
    let journal_backup = backup_dir.to_path_buf();
    let journal_target = game_update.clone();
    UpdateReuseConfig {
        target_path: game_update,
        load_previous: Box::new(move || {
            load_valid_update_layout(&layout_dir, &backup_update_id, &layout_target)
        }),
        waste_limit: UPDATE_WASTE_LIMIT,
        crash,
        persist_journal: Box::new(move |snap| {
            write_incremental_journal(&journal_backup, &journal_target, snap)
                .map_err(|e| e.to_string())
        }),
    }
}

pub(super) fn build_update2_reuse(
    req: &InstallRequest,
    baseline: &BaselineInputs,
    state: &InstallerState,
) -> Result<Update2ReuseConfig, InstallError> {
    let game_update2 = VANILLA_ASSETS[1].game_path(&req.game_dir);
    let saved = state
        .install_cache
        .as_ref()
        .and_then(|c| c.update2.as_ref());
    Ok(Update2ReuseConfig {
        target_path: game_update2.clone(),
        backup_identity: file_identity_string(&baseline.update2_rpf)?,
        saved_key: saved.map(|u| u.key.clone()),
        saved_stamp: saved.map(|u| u.stamp.clone()),
        target_stamp: FileIdentity::from_path(&game_update2)
            .ok()
            .flatten()
            .map(FileIdentity::to_stamp_string),
    })
}

pub(super) fn file_identity_string(path: &Path) -> Result<String, InstallError> {
    FileIdentity::from_path(path)?
        .map(FileIdentity::to_stamp_string)
        .ok_or_else(|| InstallError::MissingGameFile(path.display().to_string()))
}

pub(crate) fn load_keys(home: &Path, container: Option<&Path>) -> Result<NgKeys, InstallError> {
    if let Some(path) = container {
        return Ok(NgKeys::from_container(path)?);
    }
    if let Some(path) = env::var_os("RUST_ORACLE_CONTAINER") {
        return Ok(NgKeys::from_container(PathBuf::from(path))?);
    }
    for name in ["GTA5增强版字体包安装器.exe", "GTA5字体包安装器.exe"] {
        let path = home.join(name);
        if path.is_file() {
            return Ok(NgKeys::from_container(path)?);
        }
    }
    Ok(NgKeys::from_environment()?)
}

pub(super) fn create_work_dir(home_dir: &Path) -> Result<PathBuf, InstallError> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = home_dir.join(format!(".work-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|source| InstallError::Io {
        path: dir.clone(),
        source,
    })?;
    Ok(dir)
}

pub(super) fn env_crash_point() -> Option<CrashPoint> {
    match env::var("RUST_TEST_CRASH").ok().as_deref() {
        Some("after-append") => Some(CrashPoint::AfterAppend),
        Some("mid-header") => Some(CrashPoint::MidHeader),
        _ => None,
    }
}

pub(super) fn emit(
    cb: Option<&dyn Fn(InstallProgress)>,
    stage: &'static str,
    msg: &str,
    pct: Option<u8>,
) {
    if let Some(cb) = cb {
        cb(InstallProgress {
            stage,
            message: msg.to_owned(),
            percent: pct,
        });
    }
}

pub(super) fn discard_work_dir(work_dir: &Path, recover_from: Option<&Path>) {
    let _ = fs::remove_dir_all(work_dir);
    if let Some(backup_dir) = recover_from {
        let _ = recover_incremental(backup_dir);
    }
}
