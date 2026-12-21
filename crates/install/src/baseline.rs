use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use engine::baseline::{
    self, FileStamp, FontBaselineCache, GAME_BUILD, VANILLA_ASSETS, VanillaAsset,
};

use crate::{
    error::InstallError,
    game::verify_game_exe_cached,
    state::{GameAssetRecord, InstallerState, save_state},
    transaction::timings::{BaselineTimings, elapsed_ms, measure},
};

/// Verified baseline backup paths returned by `ensure_vanilla_backups` (`nf`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaselineInputs {
    pub update_rpf: PathBuf,
    pub update2_rpf: PathBuf,
    pub rpf_cache: PathBuf,
    pub common_rpf: Option<PathBuf>,
    pub warnings: Vec<String>,
    pub trusted_update: Option<baseline::FileIdentity>,
    pub(crate) adopted_game_stamps: [Option<FileStamp>; 3],
}

/// Streams a file in 4 MiB chunks and returns its lowercase hex SHA-256 (`Jr`).
pub fn hash_file_sha256(
    path: &Path,
    on_progress: Option<&dyn Fn(u64, u64)>,
) -> Result<String, InstallError> {
    Ok(baseline::hash_file_sha256(path, on_progress)?)
}

/// Computes SHA-256 digests for multiple files concurrently across OS threads.
pub fn hash_files_parallel(paths: &[PathBuf]) -> Result<Vec<String>, InstallError> {
    Ok(baseline::hash_files_parallel(paths)?)
}

/// Verifies `backup_dir/update.rpf` matches the build 1158 vanilla archive (`validateFontBaseline191`).
pub fn validate_font_baseline(
    backup_dir: &Path,
    cache: Option<&FontBaselineCache>,
) -> Result<(), InstallError> {
    Ok(baseline::validate_font_baseline(backup_dir, cache)?)
}

/// Checks whether a flat backup directory holds valid cached stamps for `update.rpf` and `rpf.cache` (`tf`).
pub fn backup_summary(backup_dir: &Path, state: &InstallerState) -> (bool, bool) {
    let ok = |name: &str| {
        let path = backup_dir.join(name);
        let Some(recorded) = state.backup.get(name) else {
            return false;
        };
        FileStamp::from_path(&path).is_ok_and(|cur| cur.matches(*recorded))
    };
    (ok("update.rpf"), ok("rpf.cache"))
}

/// Verifies game assets against build 1158 baseline and ensures flat backups exist (`nf`).
/// Uses `state` file-stamp caches to skip hashing unchanged files and hashes uncached assets in parallel.
pub fn ensure_vanilla_backups(
    game_dir: &Path,
    backup_dir: &Path,
    vanilla_dir: Option<&Path>,
    state: &mut InstallerState,
) -> Result<BaselineInputs, InstallError> {
    ensure_vanilla_backups_timed(
        game_dir,
        backup_dir,
        vanilla_dir,
        state,
        true,
        &mut BaselineTimings::default(),
    )
}

pub(crate) fn ensure_vanilla_backups_timed(
    game_dir: &Path,
    backup_dir: &Path,
    vanilla_dir: Option<&Path>,
    state: &mut InstallerState,
    verify_game_files: bool,
    timings: &mut BaselineTimings,
) -> Result<BaselineInputs, InstallError> {
    let exe = measure(&mut timings.exe_ms, || {
        verify_game_exe_cached(game_dir, state)
    })?;
    let t = Instant::now();
    let mut warnings = Vec::new();
    if let Some(warn) = exe.warning {
        warnings.push(warn);
    }

    fs::create_dir_all(backup_dir).map_err(|source| InstallError::Io {
        path: backup_dir.to_path_buf(),
        source,
    })?;

    let stamps = collect_game_stamps(game_dir)?;
    let valid =
        VANILLA_ASSETS.map(|asset| backup_valid(backup_dir, state, &asset, verify_game_files));
    verify_game_assets(game_dir, state, &stamps, &valid)?;
    timings.game_assets_ms = elapsed_ms(t);
    let adopted_game_stamps = measure(&mut timings.backups_ms, || {
        ensure_backups(
            game_dir,
            backup_dir,
            vanilla_dir,
            state,
            verify_game_files,
            stamps,
            valid,
        )
    })?;
    if let Some(warning) = custom_baseline_warning(state, false) {
        warnings.push(warning);
    }

    measure(&mut timings.state_ms, || save_state(backup_dir, state))?;
    let common = game_dir.join("common.rpf");
    let update_rpf = backup_dir.join("update.rpf");
    let trusted_update = baseline::FileIdentity::from_path(&update_rpf)?.filter(|identity| {
        let stamp = state.backup["update.rpf"];
        identity.size == stamp.size && identity.mtime_ns / 1_000_000 == u128::from(stamp.mtime_ms)
    });
    Ok(BaselineInputs {
        update_rpf,
        trusted_update,
        adopted_game_stamps,
        update2_rpf: backup_dir.join("update2.rpf"),
        rpf_cache: backup_dir.join("rpf.cache"),
        common_rpf: common.is_file().then_some(common),
        warnings,
    })
}

fn ensure_backups(
    game_dir: &Path,
    backup_dir: &Path,
    vanilla_dir: Option<&Path>,
    state: &mut InstallerState,
    verify_game_files: bool,
    stamps: [FileStamp; 3],
    valid: [bool; 3],
) -> Result<[Option<FileStamp>; 3], InstallError> {
    let mut adopted_game_stamps = [None; 3];
    for (i, asset) in VANILLA_ASSETS.iter().enumerate() {
        record_game_stamp(state, asset, stamps[i]);
        if !valid[i]
            && ensure_single_backup(
                game_dir,
                backup_dir,
                vanilla_dir,
                state,
                asset,
                verify_game_files,
            )?
        {
            adopted_game_stamps[i] = Some(stamps[i]);
        }
    }
    Ok(adopted_game_stamps)
}

fn record_game_stamp(state: &mut InstallerState, asset: &VanillaAsset, stamp: FileStamp) {
    if state
        .game
        .get(asset.name)
        .is_some_and(|record| record.stamp().matches(stamp))
    {
        return;
    }
    if stamp.size != asset.size {
        state
            .game
            .insert(asset.name.into(), GameAssetRecord::from_stamp(stamp, false));
    } else {
        // A skipped hash is unknown, even when this install will replace the file.
        state.game.remove(asset.name);
    }
}

fn verify_game_assets(
    game_dir: &Path,
    state: &mut InstallerState,
    stamps: &[FileStamp; 3],
    valid: &[bool; 3],
) -> Result<(), InstallError> {
    let uncached: Vec<usize> = VANILLA_ASSETS
        .iter()
        .enumerate()
        .filter(|&(i, asset)| {
            let cached = state
                .game
                .get(asset.name)
                .is_some_and(|rec| rec.stamp().matches(stamps[i]));
            !valid[i] && !cached && stamps[i].size == asset.size
        })
        .map(|(i, _)| i)
        .collect();

    let to_hash: Vec<PathBuf> = uncached
        .iter()
        .map(|&i| VANILLA_ASSETS[i].game_path(game_dir))
        .collect();
    let hashes = hash_files_parallel(&to_hash)?;
    for (&idx, digest) in uncached.iter().zip(hashes.iter()) {
        let asset = VANILLA_ASSETS[idx];
        let is_vanilla = digest == asset.sha256;
        state.game.insert(
            asset.name.to_string(),
            GameAssetRecord::from_stamp(stamps[idx], is_vanilla),
        );
    }
    Ok(())
}

fn collect_game_stamps(game_dir: &Path) -> Result<[FileStamp; 3], InstallError> {
    let mut out = Vec::with_capacity(3);
    for asset in VANILLA_ASSETS {
        let path = asset.game_path(game_dir);
        if !path.is_file() {
            return Err(InstallError::MissingGameFile(asset.game_rel_display()));
        }
        out.push(FileStamp::from_path(&path)?);
    }
    Ok([out[0], out[1], out[2]])
}

fn backup_valid(
    backup_dir: &Path,
    state: &InstallerState,
    asset: &VanillaAsset,
    verify_game_files: bool,
) -> bool {
    (!verify_game_files || state.base_is_vanilla(asset.name))
        && state.backup.get(asset.name).is_some_and(|rec| {
            FileStamp::from_path(&backup_dir.join(asset.name)).is_ok_and(|cur| cur.matches(*rec))
        })
}

fn ensure_single_backup(
    game_dir: &Path,
    backup_dir: &Path,
    vanilla_dir: Option<&Path>,
    state: &mut InstallerState,
    asset: &VanillaAsset,
    verify_game_files: bool,
) -> Result<bool, InstallError> {
    let game_path = asset.game_path(game_dir);
    let game_is_vanilla = state.game[asset.name].vanilla;
    let (src, vanilla) = if game_is_vanilla || !verify_game_files {
        (game_path.clone(), game_is_vanilla)
    } else if let Some(src) = find_vanilla_override(vanilla_dir, asset)
        && fs::metadata(&src).is_ok_and(|m| m.len() == asset.size)
        && hash_file_sha256(&src, None)? == asset.sha256
    {
        (src, true)
    } else {
        return Err(InstallError::MissingVanillaAsset {
            rel: asset.game_rel_display(),
            build: GAME_BUILD,
        });
    };

    let backup_path = backup_dir.join(asset.name);
    copy_to_backup(&src, &backup_path)?;
    state
        .backup
        .insert(asset.name.into(), FileStamp::from_path(&backup_path)?);
    if vanilla {
        state.base_vanilla.remove(asset.name);
    } else {
        state.base_vanilla.insert(asset.name.into(), false);
    }
    Ok(src == game_path)
}

pub(crate) fn custom_baseline_warning(state: &InstallerState, restoring: bool) -> Option<String> {
    let names = VANILLA_ASSETS
        .iter()
        .filter(|asset| !state.base_is_vanilla(asset.name))
        .map(|asset| asset.name)
        .collect::<Vec<_>>();
    let action = if restoring {
        "还原将使用首次备份时的文件"
    } else {
        "本次以现有备份为基础，还原会回到这份备份"
    };
    (!names.is_empty()).then(|| format!("[警告] {} 的备份不是原版。{action}。", names.join("、")))
}

fn find_vanilla_override(vanilla_dir: Option<&Path>, asset: &VanillaAsset) -> Option<PathBuf> {
    let dir = vanilla_dir?;
    let mapped = asset.game_path(dir);
    if mapped.is_file() {
        return Some(mapped);
    }
    let flat = dir.join(asset.name);
    flat.is_file().then_some(flat)
}

fn copy_to_backup(src: &Path, dst: &Path) -> Result<(), InstallError> {
    fs::copy(src, dst).map_err(|source| InstallError::Io {
        path: dst.to_path_buf(),
        source,
    })?;
    Ok(())
}
