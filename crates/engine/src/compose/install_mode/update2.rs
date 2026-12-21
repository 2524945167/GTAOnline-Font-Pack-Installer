use crate::vfs::ArchiveInputs;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use rage::{
    cache::Cache,
    crypto::NgKeys,
    rpf::{self, Archive, BlobCache, ChangeSet, Verification, WriteOptions},
};

use super::{Error, Update2ReuseConfig};
use sha2::{Digest, Sha256};

pub(super) struct Update2Emit {
    pub(super) path: Option<PathBuf>,
    pub(super) key: Option<String>,
    pub(super) reused: bool,
    pub(super) generated: bool,
    pub(super) provenance: rpf::EntryProvenance,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_update2_archive(
    originals: &ArchiveInputs,
    changes: &BTreeMap<String, ChangeSet>,
    directory: &Path,
    keys: &Arc<NgKeys>,
    cache: &mut Cache,
    verification: &mut Vec<(String, Verification)>,
    reuse: Option<Update2ReuseConfig>,
    preserved: BTreeSet<String>,
    blob_cache: Option<&dyn BlobCache>,
) -> Result<Update2Emit, Error> {
    let Some(change_set) = changes.get("update2.rpf") else {
        return Ok(Update2Emit {
            path: None,
            key: None,
            reused: false,
            generated: false,
            provenance: rpf::EntryProvenance::default(),
        });
    };
    let original = originals.open("update2.rpf")?;
    let key = reuse
        .as_ref()
        .map(|cfg| update2_plan_key(&cfg.backup_identity, change_set));
    if let (Some(cfg), Some(plan_key)) = (&reuse, &key)
        && cfg.saved_key.as_deref() == Some(plan_key.as_str())
        && cfg.saved_stamp.is_some()
        && cfg.saved_stamp == cfg.target_stamp
    {
        let existing = Archive::open(&cfg.target_path, Arc::clone(keys))?;
        cache.replace_archive(&existing)?;
        return Ok(Update2Emit {
            path: Some(cfg.target_path.clone()),
            key,
            reused: true,
            generated: false,
            provenance: change_set.entry_provenance(original, &existing, preserved)?,
        });
    }
    let path = directory.join("update2.rpf");
    original.rewrite_with_cache(&path, change_set, WriteOptions::default(), blob_cache)?;
    let reopened = Archive::open(&path, Arc::clone(keys))?;
    let report = rpf::verify(original, &reopened, change_set)?;
    if !report.problems.is_empty() {
        return Err(Error::Verification {
            archive: "update2.rpf".into(),
            problems: report.problems,
        });
    }
    cache.replace_archive(&reopened)?;
    verification.push(("update2.rpf".into(), report));
    Ok(Update2Emit {
        generated: true,
        provenance: change_set.entry_provenance(original, &reopened, preserved)?,
        path: Some(path),
        key,
        reused: false,
    })
}

fn update2_plan_key(backup_identity: &str, changes: &ChangeSet) -> String {
    let mut hash = Sha256::new();
    hash.update(b"update2-plan-v1\0");
    hash.update(backup_identity.as_bytes());
    hash.update([0]);
    hash.update(changes.fingerprint());
    let digest: [u8; 32] = hash.finalize().into();
    digest.iter().fold(String::with_capacity(64), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}
