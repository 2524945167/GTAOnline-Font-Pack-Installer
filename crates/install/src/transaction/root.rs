//! Loose game-root file deployment, backup, rollback, and restoration (`Jl`/`jl`/`d0`/`ho`).

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use features::RootFileEntry;

use super::journal::{clear_readonly, set_readonly};
use crate::{
    error::InstallError,
    state::{InstallerState, RootManagedState},
};

/// Moves or copies `src` onto `dst`, clearing and restoring `dst`'s read-only flag (`ho`).
/// Falls back to copy + remove when `rename` crosses filesystem boundaries.
pub fn place_file(src: &Path, dst: &Path, move_file: bool) -> Result<(), InstallError> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|source| InstallError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let was_ro = clear_readonly(dst);
    let result = if move_file {
        move_with_fallback(src, dst)
    } else {
        fs::copy(src, dst)
            .map(|_| ())
            .map_err(|source| InstallError::Io {
                path: dst.to_path_buf(),
                source,
            })
    };
    if was_ro {
        set_readonly(dst, true);
    }
    result
}

fn move_with_fallback(src: &Path, dst: &Path) -> Result<(), InstallError> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst).map_err(|source| InstallError::Io {
                path: dst.to_path_buf(),
                source,
            })?;
            let _ = fs::remove_file(src);
            Ok(())
        }
    }
}

/// Synchronizes loose game-root files against `entries` (`Jl` in Node).
/// Passing an empty slice restores all backed-up files and deletes installer-created files.
pub fn sync_root_files(
    game_dir: &Path,
    backup_dir: &Path,
    state: &mut InstallerState,
    entries: &[RootFileEntry],
) -> Result<(), InstallError> {
    let prev = state.root.clone().unwrap_or_default();
    let mut backed: BTreeSet<String> = prev.backed.into_iter().collect();
    let mut absent: BTreeSet<String> = prev.absent.into_iter().collect();
    let prev_files: BTreeSet<String> = prev.files.iter().map(|s| s.to_lowercase()).collect();
    let next_keys: BTreeSet<String> = entries.iter().map(|e| e.to.to_lowercase()).collect();

    for old in &prev.files {
        if !next_keys.contains(&old.to_lowercase()) {
            restore_single_root(game_dir, backup_dir, old, &mut backed, &mut absent)?;
        }
    }

    let mut newly_tracked = Vec::new();
    let deploy_res = deploy_entries(
        game_dir,
        backup_dir,
        entries,
        &prev_files,
        &mut backed,
        &mut absent,
        &mut newly_tracked,
    );
    if let Err(err) = deploy_res {
        for tracked in newly_tracked.iter().rev() {
            let _ = restore_single_root(game_dir, backup_dir, tracked, &mut backed, &mut absent);
        }
        return Err(err);
    }

    state.root = Some(RootManagedState {
        files: entries.iter().map(|e| e.to.clone()).collect(),
        backed: backed.into_iter().collect(),
        absent: absent.into_iter().collect(),
        extra: prev.extra,
    });
    Ok(())
}

fn deploy_entries(
    game_dir: &Path,
    backup_dir: &Path,
    entries: &[RootFileEntry],
    prev_files: &BTreeSet<String>,
    backed: &mut BTreeSet<String>,
    absent: &mut BTreeSet<String>,
    newly_tracked: &mut Vec<String>,
) -> Result<(), InstallError> {
    for entry in entries {
        let key = entry.to.to_lowercase();
        let target = join_safe_rel(game_dir, &entry.to)?;
        if entry.keep && prev_files.contains(&key) && target.exists() {
            continue;
        }
        if !backed.contains(&key) && !absent.contains(&key) {
            if target.exists() {
                let bpath = join_safe_rel(&backup_dir.join("root"), &entry.to)?;
                if let Some(parent) = bpath.parent() {
                    fs::create_dir_all(parent).map_err(|source| InstallError::Io {
                        path: parent.to_path_buf(),
                        source,
                    })?;
                }
                fs::copy(&target, &bpath).map_err(|source| InstallError::Io {
                    path: bpath,
                    source,
                })?;
                backed.insert(key.clone());
            } else {
                absent.insert(key.clone());
            }
            newly_tracked.push(entry.to.clone());
        }
        place_file(&entry.from, &target, false)?;
    }
    Ok(())
}

fn restore_single_root(
    game_dir: &Path,
    backup_dir: &Path,
    rel: &str,
    backed: &mut BTreeSet<String>,
    absent: &mut BTreeSet<String>,
) -> Result<(), InstallError> {
    let key = rel.to_lowercase();
    let target = join_safe_rel(game_dir, rel)?;
    let bpath = join_safe_rel(&backup_dir.join("root"), rel)?;
    if backed.contains(&key) && bpath.exists() {
        let _ = clear_readonly(&target);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|source| InstallError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::copy(&bpath, &target).map_err(|source| InstallError::Io {
            path: target,
            source,
        })?;
        let _ = clear_readonly(&bpath);
        let _ = fs::remove_file(&bpath);
        prune_empty_dirs(&backup_dir.join("root"), rel);
    } else if absent.contains(&key) {
        let _ = clear_readonly(&target);
        let _ = fs::remove_file(&target);
        prune_empty_dirs(game_dir, rel);
    }
    backed.remove(&key);
    absent.remove(&key);
    Ok(())
}

/// Removes empty parent directories of `root/rel` stopping before `root` (`d0` in Node).
fn prune_empty_dirs(root: &Path, rel: &str) {
    let Ok(full) = join_safe_rel(root, rel) else {
        return;
    };
    let mut cur = full.parent();
    while let Some(dir) = cur {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
    }
}

/// Joins a relative forward-slash path under `root`, rejecting any traversal or drive prefix.
pub(crate) fn join_safe_rel(root: &Path, rel: &str) -> Result<PathBuf, InstallError> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(InstallError::UnsafePath(rel.to_owned()));
    }
    let mut out = root.to_path_buf();
    for seg in trimmed.replace('\\', "/").split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') || seg.contains('\0') {
            return Err(InstallError::UnsafePath(rel.to_owned()));
        }
        out.push(seg);
    }
    Ok(out)
}
