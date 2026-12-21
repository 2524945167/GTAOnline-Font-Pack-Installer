use std::fs;

use std::{collections::BTreeMap, path::Path};

use engine::{
    baseline::{FileIdentity, FileStamp, VANILLA_ASSETS},
    compose::{ExternalArchive, InstallComposeOutput},
};

use crate::{
    baseline::BaselineInputs,
    error::InstallError,
    state::{ArchiveRecord, InstallerState},
};

use super::{commit::file_identity_string, install::InstallRequest};

pub(super) fn load_external(
    req: &InstallRequest,
    baseline: &BaselineInputs,
    state: &InstallerState,
) -> Result<[Option<ExternalArchive>; 2], InstallError> {
    if req.verify_game_files {
        return Ok([None, None]);
    }
    Ok([
        archive_input(0, req, &baseline.update_rpf, baseline, state)?,
        archive_input(1, req, &baseline.update2_rpf, baseline, state)?,
    ])
}

fn archive_input(
    index: usize,
    req: &InstallRequest,
    base_path: &Path,
    baseline: &BaselineInputs,
    state: &InstallerState,
) -> Result<Option<ExternalArchive>, InstallError> {
    let asset = &VANILLA_ASSETS[index];
    let path = asset.game_path(&req.game_dir);
    let stamp = FileStamp::from_path(&path)?;
    let identity = file_identity_string(&path)?;
    if baseline.adopted_game_stamps[index] == Some(stamp) {
        return Ok(None);
    }
    let base = file_identity_string(base_path)?;
    if let Some(previous) = state.pending_archives.get(asset.name).filter(|record| {
        record.path == path.to_string_lossy() && same_stamp(&record.stamp, &identity)
    }) {
        return Ok(Some(ExternalArchive {
            path,
            stamp: identity,
            previous: previous.entries.clone(),
            stamp_matches: previous.base == base,
            legacy: false,
        }));
    }
    if let Some(previous) = state
        .archives
        .get(asset.name)
        .filter(|record| record.path == path.to_string_lossy())
    {
        return Ok(Some(ExternalArchive {
            path,
            stamp: identity.clone(),
            previous: previous.entries.clone(),
            stamp_matches: previous.stamp == identity && previous.base == base,
            legacy: false,
        }));
    }
    let cache = state
        .install_cache
        .as_ref()
        .and_then(|cache| cache.update2.as_ref());
    let legacy_match = if index == 0 {
        state.installed_stamp == Some(stamp)
    } else {
        cache.is_some_and(|cache| cache.stamp == identity)
    };
    let vanilla = state
        .game
        .get(asset.name)
        .is_some_and(|record| record.vanilla && record.stamp().matches(stamp));
    Ok(Some(ExternalArchive {
        path,
        stamp: identity,
        previous: Default::default(),
        stamp_matches: legacy_match || vanilla,
        legacy: !state.installed.is_empty() && state.archives.is_empty(),
    }))
}

fn same_stamp(a: &str, b: &str) -> bool {
    FileIdentity::parse(a)
        .zip(FileIdentity::parse(b))
        .is_some_and(|(a, b)| a.size == b.size && a.mtime_ns == b.mtime_ns)
}

pub(super) fn output_records(
    backup: &Path,
    game: &Path,
    sources: [&Path; 2],
    composed: &InstallComposeOutput,
) -> Result<BTreeMap<String, ArchiveRecord>, InstallError> {
    VANILLA_ASSETS
        .iter()
        .zip(sources)
        .zip(&composed.provenance)
        .map(|((asset, source), entries)| {
            let path = asset.game_path(game);
            Ok((
                asset.name.into(),
                ArchiveRecord {
                    path: path.to_string_lossy().into_owned(),
                    stamp: file_identity_string(source)?,
                    base: file_identity_string(&backup.join(asset.name))?,
                    entries: entries.clone(),
                },
            ))
        })
        .collect()
}

pub(super) fn verify_staged_outputs(
    composed: &InstallComposeOutput,
    game_update: &Path,
    game_update2: &Path,
    state: &InstallerState,
) -> Result<(), InstallError> {
    for (i, (expected, path)) in composed
        .external_stamps
        .iter()
        .zip([game_update, game_update2])
        .enumerate()
    {
        if let Some(expected) = expected
            && (i != 0 || !composed.update_incremental)
            && &file_identity_string(path)? != expected
        {
            return Err(InstallError::InvalidRequest(format!(
                "合成期间游戏文件发生变化：{}",
                path.display()
            )));
        }
    }
    if composed.update_incremental {
        let actual = fs::metadata(game_update)
            .map_err(|source| InstallError::Io {
                path: game_update.to_path_buf(),
                source,
            })?
            .len();
        if Some(actual) != composed.update_incremental_size {
            return Err(InstallError::IncompleteOutput("update.rpf".into()));
        }
    } else if !composed.update.is_file() {
        return Err(InstallError::IncompleteOutput("update.rpf".into()));
    }
    if !composed.cache.is_file() {
        return Err(InstallError::IncompleteOutput("rpf.cache".into()));
    }
    if composed.update2_generated && !composed.update2.is_file() {
        return Err(InstallError::IncompleteOutput("update2.rpf".into()));
    }
    if composed.update2_reused {
        let expected = state
            .install_cache
            .as_ref()
            .and_then(|c| c.update2.as_ref())
            .map(|u| u.stamp.as_str());
        let actual = FileIdentity::from_path(game_update2)
            .ok()
            .flatten()
            .map(FileIdentity::to_stamp_string);
        if expected.is_none() || actual.as_deref() != expected {
            return Err(InstallError::IncompleteOutput("update2.rpf".into()));
        }
    }
    Ok(())
}
