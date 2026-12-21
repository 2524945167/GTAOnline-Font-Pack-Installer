use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rage::{
    crypto::NgKeys,
    rpf::{self, AppendOutcome, Archive, ArchiveSnapshot, ChangeSet, Verification},
};

use super::{Error, UpdateReuseConfig};

pub(super) fn readback_update(
    original: &Archive,
    change_set: &ChangeSet,
    keys: &Arc<NgKeys>,
    path: &Path,
    append: Option<&rpf::AppendReadback>,
) -> Result<(Archive, Verification), Error> {
    let reopened = match append {
        Some(append) => append.reopen(original)?,
        None => Archive::open(path, Arc::clone(keys))?,
    };
    let report = match append {
        Some(append) => rpf::verify_append(original, &reopened, change_set, append)?,
        None => rpf::verify(original, &reopened, change_set)?,
    };
    if !report.problems.is_empty() {
        return Err(Error::Verification {
            archive: "update.rpf".into(),
            problems: report.problems,
        });
    }
    Ok((reopened, report))
}

type UpdateWrite = (
    PathBuf,
    ArchiveSnapshot,
    Option<rpf::AppendReadback>,
    Option<String>,
);

pub(super) fn run_update_plan(
    plan: &rpf::WritePlan<'_>,
    dest: &Path,
    cfg: UpdateReuseConfig<'_>,
) -> Result<UpdateWrite, Error> {
    let full = |reason| {
        Ok((
            dest.to_path_buf(),
            plan.write_full(dest)?,
            None,
            Some(reason),
        ))
    };
    match plan.append_in_place(
        &cfg.target_path,
        cfg.load_previous,
        cfg.waste_limit,
        cfg.crash,
        cfg.persist_journal,
    )? {
        AppendOutcome::Appended {
            snapshot, readback, ..
        } => Ok((cfg.target_path, snapshot, Some(readback), None)),
        AppendOutcome::Fallback { reason } => full(reason),
    }
}
