//! Vanilla restoration (`ea` in Node): recover pending journal, restore archives from verified
//! backups, restore/remove managed loose root files, and reset installation state.

use std::path::PathBuf;

use engine::baseline::{FileStamp, VANILLA_ASSETS};

use super::{
    check_game_not_running,
    install::InstallProgress,
    journal::{recover_incremental, remove_update_layout},
    root::{place_file, sync_root_files},
};
use crate::{
    baseline::custom_baseline_warning,
    error::InstallError,
    game::verify_game_exe_cached,
    state::{GameAssetRecord, load_state, save_state},
};

/// Request payload for `restore` (maps 1:1 to `/api/restore` and CLI `--restore`).
#[derive(Debug, Clone)]
pub struct RestoreRequest {
    pub home_dir: PathBuf,
    pub game_dir: PathBuf,
    pub skip_process_check: bool,
    pub verify_game_files: bool,
}

/// Summary returned after restoring the game directory to vanilla state.
#[derive(Debug, Clone)]
pub struct RestoreOutcome {
    pub restored_archives: Vec<String>,
    pub restored_root_files: usize,
    pub recovered_journal: bool,
    pub warnings: Vec<String>,
}

/// Restores `update.rpf`, `rpf.cache`, modified `update2.rpf`, and managed root files (`ea`).
/// Preserves user `params`, imported custom fonts, and vanilla backups.
pub fn restore(
    req: &RestoreRequest,
    on_progress: Option<&dyn Fn(InstallProgress)>,
) -> Result<RestoreOutcome, InstallError> {
    emit(on_progress, "check", "检查游戏进程与上次写入状态", Some(5));
    check_game_not_running(req.skip_process_check)?;
    let backup_dir = req.home_dir.join("backup");
    let recovered_journal = recover_incremental(&backup_dir)?;

    let mut state = load_state(&backup_dir);
    let exe = verify_game_exe_cached(&req.game_dir, &mut state)?;
    let mut warnings = Vec::new();
    if let Some(warn) = exe.warning {
        warnings.push(warn);
    }

    if let Some(warning) = custom_baseline_warning(&state, true) {
        warnings.push(warning);
    }
    let mut restored_archives = Vec::new();

    emit(on_progress, "restore", "从原版备份还原归档", Some(30));
    for asset in VANILLA_ASSETS {
        if let Some(name) = restore_single_archive(&asset, req, &backup_dir, &mut state)? {
            restored_archives.push(name);
        }
    }

    restored_archives.extend(super::targets::restore(
        &req.game_dir,
        &backup_dir,
        &mut state,
    )?);

    emit(on_progress, "root", "还原游戏根目录文件", Some(80));
    let restored_root_files = state.root.as_ref().map_or(0, |r| r.files.len());
    sync_root_files(&req.game_dir, &backup_dir, &mut state, &[])?;

    remove_update_layout(&backup_dir);
    state.installed.clear();
    state.versions.clear();
    state.installed_stamp = None;
    state.install_cache = None;
    state.archives.clear();
    state.pending_archives.clear();
    save_state(&backup_dir, &state)?;

    let message = if state.base_vanilla.is_empty() {
        "已还原为原版"
    } else {
        "备份还原完成"
    };
    emit(on_progress, "done", message, Some(100));
    Ok(RestoreOutcome {
        restored_archives,
        restored_root_files,
        recovered_journal,
        warnings,
    })
}

fn restore_single_archive(
    asset: &engine::baseline::VanillaAsset,
    req: &RestoreRequest,
    backup_dir: &std::path::Path,
    state: &mut crate::state::InstallerState,
) -> Result<Option<String>, InstallError> {
    let game_path = asset.game_path(&req.game_dir);
    if matches!(asset.name, "update.rpf" | "rpf.cache")
        && state.game.get(asset.name).is_some_and(|record| {
            record.vanilla
                && FileStamp::from_path(&game_path).is_ok_and(|stamp| stamp.matches(record.stamp()))
        })
    {
        return Ok(None);
    }
    if asset.name == "update2.rpf" {
        let game = state.game.get(asset.name);
        let skip = if req.verify_game_files {
            game.is_none_or(|record| record.vanilla)
        } else {
            game.is_some_and(|record| {
                record.vanilla
                    && FileStamp::from_path(&game_path)
                        .is_ok_and(|stamp| stamp.matches(record.stamp()))
            })
        };
        if skip {
            return Ok(None);
        }
    }
    let backup_path = backup_dir.join(asset.name);
    if !backup_path.is_file() {
        return Err(InstallError::BackupMissing(asset.name.to_owned()));
    }
    let expected = state
        .backup
        .get(asset.name)
        .ok_or_else(|| InstallError::BackupMissing(asset.name.to_owned()))?;
    let actual = FileStamp::from_path(&backup_path)?;
    if !actual.matches(*expected) {
        return Err(InstallError::BackupCorrupt(asset.name.to_owned()));
    }
    place_file(&backup_path, &game_path, false)?;
    let restored_stamp = FileStamp::from_path(&game_path)?;
    state.game.insert(
        asset.name.to_owned(),
        GameAssetRecord::from_stamp(restored_stamp, state.base_is_vanilla(asset.name)),
    );
    Ok(Some(asset.name.to_owned()))
}

fn emit(cb: Option<&dyn Fn(InstallProgress)>, stage: &'static str, msg: &str, pct: Option<u8>) {
    if let Some(cb) = cb {
        cb(InstallProgress {
            stage,
            message: msg.to_owned(),
            percent: pct,
        });
    }
}
