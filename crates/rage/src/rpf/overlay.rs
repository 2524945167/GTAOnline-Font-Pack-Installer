use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

use sha2::{Digest, Sha256};

use super::{Archive, ChangeSet, EntryKind, EntryRef, Error, NewEntry, Source, verify::hex_lower};

/// A reference to an existing stored payload, kept on disk until the writer copies it.
pub struct StoredEntry {
    source: Source,
    offset: u64,
    pub(super) length: u64,
    pub(super) kind: EntryKind,
    pub(super) name: String,
    pub(super) digest: [u8; 32],
}

impl StoredEntry {
    fn new(entry: EntryRef<'_>, digest: [u8; 32]) -> Self {
        Self {
            source: entry.archive.source.clone(),
            offset: entry.stored_offset(),
            length: entry.entry().length,
            kind: entry.entry().kind,
            name: entry.entry().name.clone(),
            digest,
        }
    }

    pub(super) fn write(&self, sink: &mut impl Write, scratch: &mut [u8]) -> Result<(), Error> {
        for offset in (0..self.length).step_by(scratch.len()) {
            let length = (self.length - offset).min(scratch.len() as u64) as usize;
            self.source
                .read_at(self.offset + offset, &mut scratch[..length])?;
            sink.write_all(&scratch[..length])?;
        }
        Ok(())
    }

    pub(super) fn matches(&self, entry: EntryRef<'_>) -> Result<bool, Error> {
        Ok(entry.entry().kind == self.kind && payload_digest(entry)? == self.digest)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntryProvenance {
    pub owned: BTreeMap<String, String>,
    pub preserved: BTreeSet<String>,
    pub removed: BTreeSet<String>,
}

#[derive(Default)]
pub struct OverlayReport {
    pub preserved: BTreeSet<String>,
    pub conflicts: Vec<String>,
    pub deleted: Vec<String>,
    pub unsupported: Vec<String>,
}

impl ChangeSet {
    fn component_paths(&self, base: &Archive) -> Result<BTreeSet<String>, Error> {
        self.files.keys().map(|path| base.normalize(path)).collect()
    }

    /// Collects hashes from verified output, including leaves of installer-provided subarchives.
    pub fn entry_provenance(
        &self,
        base: &Archive,
        output: &Archive,
        preserved: BTreeSet<String>,
    ) -> Result<EntryProvenance, Error> {
        let component_paths = self.component_paths(base)?;
        let owns = |path: &str| {
            !preserved.contains(path)
                && !has_ancestor(path, |parent| preserved.contains(parent))
                && (component_paths.contains(path)
                    || has_ancestor(path, |parent| component_paths.contains(parent)))
        };
        let mut result = EntryProvenance::default();
        let mut compare = EntryComparison::default();
        for after in output.entries().filter(|entry| !entry.entry().is_dir()) {
            let path = after.entry().path();
            if owns(path)
                && (after.nested().is_none() || base.find(path).is_none())
                && !compare.same(base.find(path), after)?
            {
                result
                    .owned
                    .insert(path.into(), hex_lower(&ownership_digest(after)?));
            }
        }
        for before in base.entries().filter(|entry| !entry.entry().is_dir()) {
            let path = before.entry().path();
            if owns(path) && output.find(path).is_none() {
                result.removed.insert(path.into());
            }
        }
        result.preserved = preserved;
        Ok(result)
    }

    /// Carries raw external changes into the same plan used to write and verify component changes.
    pub fn preserve_external(
        &mut self,
        base: &Archive,
        current: &Archive,
        previous: &EntryProvenance,
        stamp_matches: bool,
    ) -> Result<OverlayReport, Error> {
        let component_paths = self.component_paths(base)?;
        let mut report = OverlayReport::default();
        let mut compare = EntryComparison::default();
        let mut whole = BTreeSet::<String>::new();
        for entry in current.entries().filter(|entry| !entry.entry().is_dir()) {
            let path = entry.entry().path();
            if stamp_matches && !previous.preserved.contains(path) {
                continue;
            }
            if has_ancestor(path, |parent| whole.contains(parent)) {
                continue;
            }
            let before = base.find(path);
            if entry.nested().is_some()
                && (before.is_some_and(|before| before.nested().is_some())
                    || previous.owned.contains_key(path))
            {
                continue;
            }
            if !stamp_matches && compare.same(before, entry)? {
                continue;
            }
            let digest = payload_digest(entry)?;
            if !stamp_matches
                && let Some(hash) = previous.owned.get(path)
                && (*hash == hex_lower(&digest) || *hash == hex_lower(&ownership_digest(entry)?))
            {
                continue;
            }
            if entry.nested().is_some() {
                whole.insert(path.into());
            }
            self.apply_external(base, entry, digest, &component_paths, &mut report)?;
        }
        if !stamp_matches {
            report.deleted = deleted_paths(base, current, previous);
        }
        Ok(report)
    }

    fn apply_external(
        &mut self,
        base: &Archive,
        entry: EntryRef<'_>,
        digest: [u8; 32],
        component_paths: &BTreeSet<String>,
        report: &mut OverlayReport,
    ) -> Result<(), Error> {
        let path = entry.entry().path();
        let prefix = format!("{path}/");
        if component_paths.contains(path)
            || has_ancestor(path, |parent| component_paths.contains(parent))
            || component_paths
                .range(prefix.clone()..)
                .next()
                .is_some_and(|child| child.starts_with(&prefix))
        {
            report.conflicts.push(path.into());
        } else if base
            .find(path)
            .is_some_and(|before| before.entry().is_dir())
            || has_ancestor(path, |parent| match base.find(parent) {
                Some(before) => !before.entry().is_dir() && before.nested().is_none(),
                None => entry
                    .archive
                    .find(parent)
                    .is_some_and(|ancestor| ancestor.nested().is_some()),
            })
        {
            report.unsupported.push(path.into());
        } else {
            self.put(
                &format!("{}/{path}", base.root().name()),
                NewEntry::Stored(StoredEntry::new(entry, digest)),
            )?;
            report.preserved.insert(path.into());
        }
        Ok(())
    }
}

fn deleted_paths(base: &Archive, current: &Archive, previous: &EntryProvenance) -> Vec<String> {
    base.entries()
        .filter(|entry| !entry.entry().is_dir())
        .map(|entry| entry.entry().path())
        .filter(|path| !previous.removed.contains(*path) && current.find(path).is_none())
        .filter(|path| {
            !has_ancestor(path, |parent| {
                base.find(parent)
                    .is_some_and(|entry| entry.nested().is_some())
                    && current.find(parent).is_none()
            })
        })
        .map(str::to_owned)
        .collect()
}

fn has_ancestor(path: &str, mut predicate: impl FnMut(&str) -> bool) -> bool {
    path.match_indices('/').any(|(i, _)| predicate(&path[..i]))
}

#[derive(Default)]
struct EntryComparison {
    left: Vec<u8>,
    right: Vec<u8>,
}

impl EntryComparison {
    fn same(&mut self, before: Option<EntryRef<'_>>, after: EntryRef<'_>) -> Result<bool, Error> {
        let Some(before) = before else {
            return Ok(false);
        };
        if before.entry().kind != after.entry().kind || before.entry().name != after.entry().name {
            return Ok(false);
        }
        if self.left.is_empty() {
            self.left.resize(1024 * 1024, 0);
            self.right.resize(1024 * 1024, 0);
        }
        before.stored_eq_with(after, &mut self.left, &mut self.right)
    }
}

// Recompression of an installer-owned binary does not change its contents.
fn ownership_digest(entry: EntryRef<'_>) -> Result<[u8; 32], Error> {
    if entry.nested().is_some() {
        return payload_digest(entry);
    }
    let mut hash = Sha256::new();
    match entry.entry().kind {
        EntryKind::Binary {
            packed: 0,
            encrypted: 0,
            ..
        } => hash_stored(entry, &mut hash)?,
        kind => {
            let Ok(bytes) = entry.read_logical() else {
                return payload_digest(entry);
            };
            if let EntryKind::Resource {
                system, graphics, ..
            } = kind
            {
                hash.update(system.to_le_bytes());
                hash.update(graphics.to_le_bytes());
            }
            hash.update(bytes);
        }
    }
    Ok(hash.finalize().into())
}

fn payload_digest(entry: EntryRef<'_>) -> Result<[u8; 32], Error> {
    let mut hash = Sha256::new();
    let meta = entry.entry();
    hash.update(meta.name.as_bytes());
    hash.update([0]);
    let (tag, fields) = match meta.kind {
        EntryKind::Binary {
            packed,
            size,
            encrypted,
        } => (1, [packed, size, encrypted]),
        EntryKind::Resource {
            packed,
            system,
            graphics,
        } => (2, [packed, system, graphics]),
        EntryKind::Directory { .. } => return Err(Error::Format(meta.path.clone())),
    };
    hash.update([tag]);
    for field in fields {
        hash.update(field.to_le_bytes());
    }
    hash_stored(entry, &mut hash)?;
    Ok(hash.finalize().into())
}

fn hash_stored(entry: EntryRef<'_>, hash: &mut Sha256) -> Result<(), Error> {
    let length = entry.entry().length;
    let mut buffer = vec![0u8; length.min(1024 * 1024) as usize];
    for offset in (0..length).step_by(buffer.len().max(1)) {
        let count = (length - offset).min(buffer.len() as u64) as usize;
        entry
            .archive
            .source
            .read_at(entry.stored_offset() + offset, &mut buffer[..count])?;
        hash.update(&buffer[..count]);
    }
    Ok(())
}
