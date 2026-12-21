use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use engine::{
    baseline::{FileStamp, hash_file_sha256},
    compose::{ExternalArchive, InstallComposeOutput, additional_archives},
};

use crate::{
    error::InstallError,
    state::{ArchiveBackup, ArchiveRecord, GameAssetRecord, InstallerState},
};

use super::{
    commit::file_identity_string,
    install::InstallRequest,
    root::{join_safe_rel, place_file},
};

pub(super) fn original_paths(
    req: &InstallRequest,
    backup: &Path,
    state: &InstallerState,
) -> Result<BTreeMap<String, PathBuf>, InstallError> {
    let mut paths = additional_archives(&req.game_dir)?;
    for (name, record) in &state.archive_backups {
        let path = join_safe_rel(backup, name)?;
        if !FileStamp::from_path(&path)?.matches(record.stamp) {
            return Err(InstallError::BackupCorrupt(name.clone()));
        }
        paths.insert(name.clone(), path);
    }
    Ok(paths)
}

pub(super) fn prepare(
    backup: &Path,
    game: &Path,
    state: &mut InstallerState,
    composed: &InstallComposeOutput,
) -> Result<(), InstallError> {
    for (name, stamp) in &composed.additional_stamps {
        let path = join_safe_rel(game, name)?;
        if file_identity_string(&path)? != *stamp {
            return Err(InstallError::InvalidRequest(format!(
                "合成期间游戏文件发生变化：{}",
                path.display()
            )));
        }
    }
    for (name, output) in &composed.archives {
        let source = join_safe_rel(game, name)?;
        let path = join_safe_rel(backup, name)?;
        if !state.archive_backups.contains_key(name) {
            if file_identity_string(&source)? != output.original_stamp {
                return Err(InstallError::InvalidRequest(format!(
                    "合成期间游戏文件发生变化：{}",
                    source.display()
                )));
            }
            place_file(&source, &path, false)?;
            let stamp = FileStamp::from_path(&path)?;
            let sha256 = hash_file_sha256(&path, None)?;
            state
                .archive_backups
                .insert(name.clone(), ArchiveBackup { stamp, sha256 });
        }
        state.pending_archives.insert(
            name.clone(),
            ArchiveRecord {
                path: source.to_string_lossy().into_owned(),
                stamp: file_identity_string(&output.path)?,
                base: file_identity_string(&path)?,
                entries: output.entries.clone(),
            },
        );
    }
    Ok(())
}

pub(super) fn commit(
    req: &InstallRequest,
    backup: &Path,
    state: &mut InstallerState,
    composed: &InstallComposeOutput,
) -> Result<(), InstallError> {
    for name in state.archive_backups.keys() {
        let target = join_safe_rel(&req.game_dir, name)?;
        let vanilla = if let Some(output) = composed.archives.get(name) {
            place_file(&output.path, &target, true)?;
            let mut record = state.pending_archives[name].clone();
            record.stamp = file_identity_string(&target)?;
            state.archives.insert(name.clone(), record);
            false
        } else {
            if state.game.get(name).is_some_and(|r| {
                r.vanilla && FileStamp::from_path(&target).is_ok_and(|s| s.matches(r.stamp()))
            }) {
                continue;
            }
            place_file(&join_safe_rel(backup, name)?, &target, false)?;
            state.archives.remove(name);
            true
        };
        state.game.insert(
            name.clone(),
            GameAssetRecord::from_stamp(FileStamp::from_path(&target)?, vanilla),
        );
    }
    Ok(())
}

pub(super) fn match_game(game: &Path, state: &InstallerState) -> bool {
    state.archive_backups.keys().all(|name| {
        let Some(record) = state.game.get(name) else {
            return false;
        };
        FileStamp::from_path(&game.join(name)).is_ok_and(|stamp| stamp.matches(record.stamp()))
    })
}

pub(super) fn restore(
    game: &Path,
    backup: &Path,
    state: &mut InstallerState,
) -> Result<Vec<String>, InstallError> {
    for (name, record) in &state.archive_backups {
        let path = join_safe_rel(backup, name)?;
        if !FileStamp::from_path(&path)?.matches(record.stamp)
            || hash_file_sha256(&path, None)? != record.sha256
        {
            return Err(InstallError::BackupCorrupt(name.clone()));
        }
    }
    let mut restored = Vec::new();
    for name in state.archive_backups.keys() {
        place_file(
            &join_safe_rel(backup, name)?,
            &join_safe_rel(game, name)?,
            false,
        )?;
        state.game.remove(name);
        restored.push(name.clone());
    }
    state.archive_backups.clear();
    Ok(restored)
}

pub(super) fn external(
    req: &InstallRequest,
    backup: &Path,
    state: &InstallerState,
) -> Result<BTreeMap<String, ExternalArchive>, InstallError> {
    let mut inputs = BTreeMap::new();
    if req.verify_game_files {
        return Ok(inputs);
    }
    for name in state.archive_backups.keys() {
        let path = join_safe_rel(&req.game_dir, name)?;
        let stamp = file_identity_string(&path)?;
        let base = file_identity_string(&join_safe_rel(backup, name)?)?;
        let previous = state
            .pending_archives
            .get(name)
            .filter(|r| r.stamp == stamp)
            .or_else(|| state.archives.get(name))
            .filter(|r| r.path == path.to_string_lossy());
        let stamp_matches = previous.map_or_else(
            || {
                state.game.get(name).is_some_and(|r| {
                    r.vanilla && FileStamp::from_path(&path).is_ok_and(|s| s.matches(r.stamp()))
                })
            },
            |r| r.stamp == stamp && r.base == base,
        );
        inputs.insert(
            name.clone(),
            ExternalArchive {
                path,
                stamp,
                stamp_matches,
                previous: previous.map(|r| r.entries.clone()).unwrap_or_default(),
                legacy: false,
            },
        );
    }
    Ok(inputs)
}
