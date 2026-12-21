use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use rage::{
    cache::Cache,
    rpf::{self, Archive, ChangeSet, Verification, WriteOptions},
};

use super::{Error, at};
use crate::vfs::ArchiveInputs;

pub fn additional_archives(game: &Path) -> Result<BTreeMap<String, PathBuf>, Error> {
    let mut paths = at(game, crate::vfs::game_archives(game))?;
    for name in [
        "update/update.rpf",
        "update/update2.rpf",
        "update.rpf",
        "update2.rpf",
    ] {
        paths.remove(name);
    }
    Ok(paths)
}

pub struct TargetArchive {
    pub path: PathBuf,
    pub original_stamp: String,
    pub entries: rpf::EntryProvenance,
}

pub(super) fn write_additional(
    output: &Path,
    originals: &ArchiveInputs,
    keys: &Arc<rage::crypto::NgKeys>,
    changes: &BTreeMap<String, ChangeSet>,
    preserved: &BTreeMap<String, rpf::OverlayReport>,
    cache: &mut Cache,
    verification: &mut Vec<(String, Verification)>,
) -> Result<BTreeMap<String, TargetArchive>, Error> {
    let mut archives = BTreeMap::new();
    for (name, changes) in changes {
        if matches!(name.as_str(), "update.rpf" | "update2.rpf") {
            continue;
        }
        let original_stamp = originals.stamp(name)?;
        let original = originals.open(name)?;
        let target = output.join("mods").join(name);
        if let Some(parent) = target.parent() {
            at(parent, fs::create_dir_all(parent))?;
        }
        original.rewrite(&target, changes, WriteOptions::default())?;
        let reopened = Archive::open(&target, Arc::clone(keys))?;
        let report = rpf::verify(original, &reopened, changes)?;
        if !report.problems.is_empty() {
            return Err(Error::Verification {
                archive: name.clone(),
                problems: report.problems,
            });
        }
        cache.replace_archive_at(name, &reopened)?;
        verification.push((name.clone(), report));
        let entries = changes.entry_provenance(
            original,
            &reopened,
            preserved
                .get(name)
                .map(|report| report.preserved.clone())
                .unwrap_or_default(),
        )?;
        archives.insert(
            name.clone(),
            TargetArchive {
                path: target,
                original_stamp,
                entries,
            },
        );
    }
    Ok(archives)
}
