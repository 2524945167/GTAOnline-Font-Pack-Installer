use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{File, OpenOptions},
    path::Path,
    sync::Arc,
};

use rayon::prelude::*;
use sha2::{Digest, Sha256};

use super::{
    Archive, BLOCK, ChangeSet, ESCAPE, Encryption, EntryKind, EntryRef, Error, NewEntry, Storage,
    write::{Change, deflate, write_escape_length},
};

#[derive(Debug, Default)]
pub struct Verification {
    pub original: usize,
    pub untouched: usize,
    pub edits: usize,
    pub added: usize,
    pub nested_checked: usize,
    pub problems: Vec<String>,
}

/// Validate the physical readback against the source and requested changes.
pub fn verify(
    original: &Archive,
    output: &Archive,
    changes: &ChangeSet,
) -> Result<Verification, Error> {
    verify_with_reuse(original, output, changes, &BTreeSet::new())
}

#[derive(Debug)]
pub struct AppendReadback {
    file: File,
    size: u64,
    entries: BTreeMap<String, (u32, u64, EntryKind)>,
    toc_sha: String,
}

impl AppendReadback {
    pub(super) fn capture(file: &File, size: u64, original: &Archive) -> Result<Archive, Error> {
        Archive::load(
            super::Source::File(Arc::new(file.try_clone()?)),
            size,
            &original.root().name,
            original.keys.clone(),
            &|_| false,
        )
    }

    pub fn reopen(&self, original: &Archive) -> Result<Archive, Error> {
        Archive::load(
            super::Source::File(Arc::new(self.file.try_clone()?)),
            self.file.metadata()?.len(),
            &original.root().name,
            original.keys.clone(),
            &|_| true,
        )
    }

    pub(super) fn new(previous: Archive, file: File, toc_sha: String) -> Self {
        Self {
            file,
            size: previous.root().size,
            entries: previous
                .entries()
                .filter(|entry| !entry.entry().is_dir())
                .map(|entry| (entry.entry().path.clone(), entry_layout(entry)))
                .collect(),
            toc_sha,
        }
    }

    fn reused_paths(&self, output: &Archive) -> BTreeSet<String> {
        output
            .root()
            .entries
            .iter()
            .filter(|entry| {
                !entry.is_dir()
                    && entry.length > 0
                    && (u64::from(entry.block) * BLOCK)
                        .checked_add(entry.length)
                        .is_some_and(|end| end <= self.size)
                    && self.entries.get(&entry.path)
                        == Some(&(entry.block, entry.length, entry.kind))
            })
            .map(|entry| entry.path.clone())
            .collect()
    }
}

fn entry_layout(entry: EntryRef<'_>) -> (u32, u64, EntryKind) {
    let entry = entry.entry();
    (entry.block, entry.length, entry.kind)
}

/// Verify an append to a previously verified archive whose file stamp still matched.
pub fn verify_append(
    original: &Archive,
    output: &Archive,
    changes: &ChangeSet,
    append: &AppendReadback,
) -> Result<Verification, Error> {
    if sha256_hex(output.root().header_toc()) != append.toc_sha {
        return Err(Error::Format("增量归档 TOC 回读不符".into()));
    }
    verify_with_reuse(original, output, changes, &append.reused_paths(output))
}

fn verify_with_reuse(
    original: &Archive,
    output: &Archive,
    changes: &ChangeSet,
    reused: &BTreeSet<String>,
) -> Result<Verification, Error> {
    let mut report = Verification::default();
    let mut requested = BTreeMap::new();
    for (path, change) in &changes.files {
        requested.insert(original.normalize(path)?, change);
        match change {
            Change::Edit(_) => report.edits += 1,
            Change::Put(_) => report.added += 1,
        }
    }
    verify_original(original, output, &requested, reused, &mut report)?;
    let change_problems: Vec<String> = requested
        .par_iter()
        .map(|(path, change)| -> Result<Option<String>, Error> {
            let Some(found) = output.find(path) else {
                return Ok(Some(format!("缺少变更条目 {path}")));
            };
            if !matches_change(original.find(path), found, change)? {
                return Ok(Some(format!("变更回读不符 {path}")));
            }
            Ok(None)
        })
        .collect::<Result<Vec<_>, Error>>()?
        .into_iter()
        .flatten()
        .collect();
    report.problems.extend(change_problems);
    for entry in output.entries().filter(|entry| !entry.entry().is_dir()) {
        let path = entry.entry().path();
        if original.find(path).is_none()
            && !requested.contains_key(path)
            && !has_replaced_parent(path, &requested)
        {
            report.problems.push(format!("未请求的新增条目 {path}"));
        }
    }
    verify_last(output, changes, &mut report)?;
    for archive in output.archives().filter(|node| {
        node.encryption() != Encryption::Ng
            && !matches!(
                requested.get(node.path()),
                Some(Change::Put(NewEntry::Stored(_)))
            )
            && !has_replaced_parent(node.path(), &requested)
    }) {
        report
            .problems
            .push(format!("归档不是 NG {}", archive.path()));
    }
    Ok(report)
}

fn verify_original(
    original: &Archive,
    output: &Archive,
    changes: &BTreeMap<String, &Change>,
    reused: &BTreeSet<String>,
    report: &mut Verification,
) -> Result<(), Error> {
    let mut candidates = 0usize;
    let mut left = vec![0u8; 4 * 1024 * 1024];
    let mut right = vec![0u8; 4 * 1024 * 1024];
    for before in original.entries().filter(|entry| !entry.entry().is_dir()) {
        report.original += 1;
        let path = before.entry().path();
        if changes.contains_key(path) || has_replaced_parent(path, changes) {
            continue;
        }
        let Some(after) = output.find(path) else {
            report.problems.push(format!("缺少原版条目 {path}"));
            continue;
        };
        if before.nested().is_some() {
            if after.nested().is_none() {
                report.problems.push(format!("嵌套归档类型改变 {path}"));
            }
            continue;
        }
        let reused_payload = reused_payload(path, reused);
        if before.entry().kind() != after.entry().kind()
            || (!reused_payload && !before.stored_eq_with(after, &mut left, &mut right)?)
        {
            report
                .problems
                .push(format!("未改条目存储数据或标志改变 {path}"));
            continue;
        }
        report.untouched += 1;
        if !reused_payload
            && before.node != 0
            && matches!(before.entry().kind(), EntryKind::Binary { .. })
            && path
                .rsplit_once('.')
                .is_some_and(|(_, ext)| matches!(ext, "meta" | "xml" | "dat" | "gfx"))
        {
            if candidates.is_multiple_of(97) {
                report.nested_checked += 1;
                if before.read()? != after.read()? {
                    report.problems.push(format!("嵌套内容回读不符 {path}"));
                }
            }
            candidates += 1;
        }
    }
    Ok(())
}

fn reused_payload(path: &str, reused: &BTreeSet<String>) -> bool {
    // The writer only touches the root TOC and bytes after the old EOF, so a reused
    // top-level archive also retains the verified bytes of its entire subtree.
    !reused.is_empty()
        && (reused.contains(path)
            || path
                .match_indices('/')
                .any(|(i, _)| reused.contains(&path[..i])))
}

fn matches_change(
    before: Option<EntryRef<'_>>,
    after: EntryRef<'_>,
    change: &Change,
) -> Result<bool, Error> {
    match change {
        Change::Put(NewEntry::Stored(entry)) => entry.matches(after),
        Change::Put(NewEntry::Archive(bytes)) => {
            Ok(after.nested().is_some() && after.read_stored()? == **bytes)
        }
        Change::Put(NewEntry::Binary { bytes, storage }) => binary_matches(after, bytes, *storage),
        Change::Put(NewEntry::Resource {
            bytes,
            system,
            graphics,
        }) => resource_matches(after, bytes, *system, *graphics),
        Change::Edit(bytes) => match before.map(|entry| entry.entry().kind()) {
            Some(EntryKind::Binary {
                encrypted, packed, ..
            }) => binary_matches(
                after,
                bytes,
                Storage {
                    compressed: packed != 0,
                    encrypted,
                },
            ),
            Some(EntryKind::Resource { .. }) if bytes.len() >= 16 => resource_matches(
                after,
                bytes,
                crate::io::le32(&bytes[8..]),
                crate::io::le32(&bytes[12..]),
            ),
            _ => Ok(false),
        },
    }
}

fn binary_matches(after: EntryRef<'_>, bytes: &[u8], storage: Storage) -> Result<bool, Error> {
    let EntryKind::Binary {
        packed,
        size,
        encrypted,
    } = after.entry().kind()
    else {
        return Ok(false);
    };
    let requested = (packed != 0) == storage.compressed && encrypted == storage.encrypted;
    let correct_storage = requested
        || (storage.compressed
            && packed == 0
            && encrypted == 0
            && (bytes.len() > ESCAPE as usize || deflate(bytes)?.len() > ESCAPE as usize));
    Ok(correct_storage && size as usize == bytes.len() && after.read()? == bytes)
}

fn resource_matches(
    after: EntryRef<'_>,
    bytes: &[u8],
    system: u32,
    graphics: u32,
) -> Result<bool, Error> {
    let EntryKind::Resource {
        system: found_system,
        graphics: found_graphics,
        ..
    } = after.entry().kind()
    else {
        return Ok(false);
    };
    if (system, graphics) != (found_system, found_graphics) {
        return Ok(false);
    }
    let stored = after.read_stored()?;
    if bytes.len() >= ESCAPE as usize && bytes.len() == stored.len() {
        let mut head = [0; 16];
        head.copy_from_slice(&bytes[..16]);
        write_escape_length(&mut head, bytes.len() as u32);
        return Ok(stored[..16] == head && stored[16..] == bytes[16..]);
    }
    Ok(stored == bytes)
}

fn has_replaced_parent(path: &str, changes: &BTreeMap<String, &Change>) -> bool {
    path.match_indices('/').any(|(i, _)| {
        matches!(
            changes.get(&path[..i]),
            Some(Change::Put(NewEntry::Archive(_) | NewEntry::Stored(_)))
        )
    })
}

fn verify_last(
    output: &Archive,
    changes: &ChangeSet,
    report: &mut Verification,
) -> Result<(), Error> {
    let marked = changes
        .last
        .iter()
        .map(|path| output.normalize(path))
        .collect::<Result<BTreeSet<_>, _>>()?;
    for path in &marked {
        let Some(entry) = output.find(path).filter(|entry| !entry.entry().is_dir()) else {
            report
                .problems
                .push(format!("缺少要求物理后置的条目 {path}"));
            continue;
        };
        if entry.owner().entries.iter().any(|other| {
            !other.is_dir()
                && !marked.contains(other.path())
                && other.block() > entry.entry().block()
        }) {
            report.problems.push(format!("条目未物理后置 {path}"));
        }
    }
    Ok(())
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    hex_lower(&digest)
}

pub(super) fn hex_lower(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
}

pub(super) fn open_append_target(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Prevent external writes or replacement between stamp validation and readback.
        options.share_mode(1); // FILE_SHARE_READ
    }
    options.open(path)
}
