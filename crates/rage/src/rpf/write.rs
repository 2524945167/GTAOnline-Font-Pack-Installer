mod incremental;
mod plan;
mod tree;

pub use incremental::{
    AppendOutcome, ArchiveSnapshot, CrashPoint, JournalSnapshot, TopEntryLayout, WritePlan,
};

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

use super::{Archive, EntryKind, Error, StoredEntry, normalize_path};

pub(super) fn deflate(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(bytes)?;
    Ok(encoder.finish()?)
}

pub(super) fn write_escape_length(data: &mut [u8], length: u32) {
    for (index, value) in [7, 14, 5, 2].into_iter().zip(length.to_le_bytes()) {
        data[index] = value;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Storage {
    pub compressed: bool,
    pub encrypted: u32,
}

impl Storage {
    pub const RAW: Self = Self {
        compressed: false,
        encrypted: 0,
    };
    pub const NG_DEFLATE: Self = Self {
        compressed: true,
        encrypted: 1,
    };
}

pub enum NewEntry {
    /// Exact stored bytes and TOC fields from another RPF.
    Stored(StoredEntry),
    Binary {
        bytes: Vec<u8>,
        storage: Storage,
    },
    /// RPF-stored resource bytes, with TOC flags supplied separately from the header.
    Resource {
        bytes: Vec<u8>,
        system: u32,
        graphics: u32,
    },
    /// An entire NG archive, encoded under the destination entry's basename.
    Archive(Arc<[u8]>),
}

pub(super) enum Change {
    Edit(Vec<u8>),
    Put(NewEntry),
}

#[derive(Default)]
pub struct ChangeSet {
    pub(super) files: BTreeMap<String, Change>,
    pub(super) last: BTreeSet<String>,
}

impl ChangeSet {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.last.is_empty()
    }

    /// Edit an existing binary or replace an existing resource container.
    pub fn edit(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), Error> {
        self.insert(path, Change::Edit(bytes))
    }

    /// Add a file or replace an existing file with an explicit storage policy.
    pub fn put(&mut self, path: &str, entry: NewEntry) -> Result<(), Error> {
        self.insert(path, Change::Put(entry))
    }

    pub fn store_last(&mut self, path: &str) -> Result<(), Error> {
        self.last.insert(normalize_path(path)?);
        Ok(())
    }

    /// Computes a deterministic SHA-256 fingerprint of all changes and `last` flags in this set.
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        for (path, change) in &self.files {
            hash.update(path.as_bytes());
            hash.update([0]);
            hash.update([u8::from(self.last.contains(path))]);
            match change {
                Change::Put(NewEntry::Stored(entry)) => {
                    hash.update([5]);
                    hash.update(entry.digest);
                }
                Change::Edit(bytes) => {
                    hash.update([1]);
                    hash.update((bytes.len() as u64).to_le_bytes());
                    hash.update(Sha256::digest(bytes));
                }
                Change::Put(NewEntry::Binary { bytes, storage }) => {
                    hash.update([2, u8::from(storage.compressed)]);
                    hash.update(storage.encrypted.to_le_bytes());
                    hash.update((bytes.len() as u64).to_le_bytes());
                    hash.update(Sha256::digest(bytes));
                }
                Change::Put(NewEntry::Resource {
                    bytes,
                    system,
                    graphics,
                }) => {
                    hash.update([3]);
                    hash.update(system.to_le_bytes());
                    hash.update(graphics.to_le_bytes());
                    hash.update((bytes.len() as u64).to_le_bytes());
                    hash.update(Sha256::digest(bytes));
                }
                Change::Put(NewEntry::Archive(bytes)) => {
                    hash.update([4]);
                    hash.update((bytes.len() as u64).to_le_bytes());
                    hash.update(Sha256::digest(bytes));
                }
            }
        }
        hash.finalize().into()
    }

    fn insert(&mut self, path: &str, change: Change) -> Result<(), Error> {
        let path = normalize_path(path)?;
        match self.files.entry(path) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(change);
                Ok(())
            }
            std::collections::btree_map::Entry::Occupied(slot) => Err(Error::Format(format!(
                "同一路径存在重复变更：{}",
                slot.key()
            ))),
        }
    }
}

/// Content-addressed blob cache for expensive entry compression/encryption (`za` in Node).
pub trait BlobCache: Send + Sync {
    fn get(&self, key: &str) -> Option<Vec<u8>>;
    fn put(&self, key: &str, bytes: &[u8]);
}

#[derive(Clone, Copy, Default)]
pub struct WriteOptions {
    /// Extra room between the root TOC and first payload.
    pub toc_reserve: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EntryIdentity {
    /// File position in the original source. Combine with the source archive identity.
    Original { offset: u64 },
    /// SHA-256 of new stored bytes, or of the nested plan and its part identities.
    Rebuilt([u8; 32]),
}

#[derive(Debug)]
pub struct EntryLayout {
    pub path: String,
    pub offset: u64,
    pub length: u64,
    pub kind: EntryKind,
    pub identity: EntryIdentity,
}

#[derive(Debug)]
pub struct Layout {
    pub size: u64,
    pub entries: Vec<EntryLayout>,
}

impl Archive {
    /// Rewrite an archive whose resulting bytes will be staged in another archive.
    pub fn rewrite_to_bytes(
        &self,
        changes: &ChangeSet,
        options: WriteOptions,
    ) -> Result<Vec<u8>, Error> {
        let plan = plan::build(self, changes, options, None)?;
        let size =
            usize::try_from(plan.size).map_err(|_| Error::Limit(self.root().name().into()))?;
        let mut bytes = Vec::with_capacity(size);
        let mut scratch = vec![0; 1024 * 1024];
        plan.write(&self.source, &mut bytes, &mut scratch)?;
        Ok(bytes)
    }

    /// Builds a reusable write plan for full rewrite or in-place incremental append.
    pub fn plan_write<'a>(
        &'a self,
        changes: &'a ChangeSet,
        options: WriteOptions,
    ) -> Result<WritePlan<'a>, Error> {
        self.plan_write_with_cache(changes, options, None)
    }

    /// Builds a reusable write plan using an optional `BlobCache` for compressed entries.
    pub fn plan_write_with_cache<'a>(
        &'a self,
        changes: &'a ChangeSet,
        options: WriteOptions,
        cache: Option<&dyn BlobCache>,
    ) -> Result<WritePlan<'a>, Error> {
        let plan = plan::build(self, changes, options, cache)?;
        Ok(WritePlan {
            archive: self,
            plan,
        })
    }

    /// Write a new file under the original archive's NG name. The destination must not exist.
    pub fn rewrite(
        &self,
        destination: impl AsRef<Path>,
        changes: &ChangeSet,
        options: WriteOptions,
    ) -> Result<Layout, Error> {
        self.rewrite_with_cache(destination, changes, options, None)
    }

    /// Write a new file using an optional content-addressed `BlobCache` for compressed entries.
    pub fn rewrite_with_cache(
        &self,
        destination: impl AsRef<Path>,
        changes: &ChangeSet,
        options: WriteOptions,
        cache: Option<&dyn BlobCache>,
    ) -> Result<Layout, Error> {
        let plan = plan::build(self, changes, options, cache)?;
        let destination = destination.as_ref();
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        let result = (|| {
            let mut writer = BufWriter::with_capacity(8 * 1024 * 1024, file);
            let mut scratch = vec![0; 1024 * 1024];
            plan.write(&self.source, &mut writer, &mut scratch)?;
            writer.flush()?;
            Ok(plan.layout())
        })();
        if result.is_err() {
            let _ = fs::remove_file(destination);
        }
        result
    }
}
