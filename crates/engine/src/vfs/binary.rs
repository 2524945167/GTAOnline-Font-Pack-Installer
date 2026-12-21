use std::sync::Arc;

use super::{
    Archive, Change, EntryKind, Error, NewEntry, Source, Storage, Vfs, archive, write_path,
};

impl Vfs<'_> {
    pub(crate) fn is_changed(&self, path: &str) -> Result<bool, Error> {
        Ok(self.changes.contains_key(&archive::normalize(path)?))
    }

    pub(crate) fn binary_template(&self, folder: &str, extension: &str) -> Result<Storage, Error> {
        let norm = archive::normalize(folder)?;
        let (root, prefix) = archive::split(&norm).ok_or_else(|| Error::Missing(norm.clone()))?;
        let archive = self.original_archive(root)?;
        archive
            .entries()
            .find_map(|entry| {
                let child = entry
                    .entry()
                    .path()
                    .strip_prefix(prefix)?
                    .strip_prefix('/')?;
                if child.contains('/') || !child.ends_with(extension) {
                    return None;
                }
                if let EntryKind::Binary {
                    packed, encrypted, ..
                } = entry.entry().kind()
                {
                    Some(Storage {
                        compressed: packed != 0,
                        encrypted,
                    })
                } else {
                    None
                }
            })
            .ok_or(Error::Missing(norm))
    }

    pub(crate) fn stage_binary(
        &mut self,
        path: &str,
        bytes: Vec<u8>,
        storage: Storage,
        source: Source,
    ) -> Result<(), Error> {
        let path = write_path(path)?;
        if self.original(&path).is_some() {
            return Err(Error::Invalid(format!("条目已存在：{path}")));
        }
        if self.place(path.clone(), bytes, source, true, false)?
            && let Some(change) = self.changes.get_mut(&path)
        {
            change.storage = Some(storage);
        }
        Ok(())
    }

    pub(crate) fn original_root_dirs(&self, root: &str) -> Vec<String> {
        let Ok(archive) = self.original_archive(root) else {
            return Vec::new();
        };
        archive
            .entries()
            .filter(|entry| {
                entry.owner().path().is_empty()
                    && matches!(entry.entry().kind(), EntryKind::Directory { .. })
                    && !entry.entry().path().is_empty()
            })
            .map(|entry| entry.entry().path().to_string())
            .collect()
    }

    pub(crate) fn original_nested_archives(&self, root: &str) -> Vec<String> {
        let Ok(archive) = self.original_archive(root) else {
            return Vec::new();
        };
        archive
            .archives()
            .filter(|node| !node.path().is_empty())
            .map(|node| format!("{root}/{}", node.path()))
            .collect()
    }

    pub(crate) fn read_original_stored(&self, path: &str) -> Result<Option<Vec<u8>>, Error> {
        let path = archive::normalize(path)?;
        self.original(&path)
            .map(rage::rpf::EntryRef::read_stored)
            .transpose()
            .map_err(Into::into)
    }
}
impl Vfs<'_> {
    pub(crate) fn original_archive(&self, name: &str) -> Result<&Archive, Error> {
        self.open_original(name)
    }

    pub(crate) fn mounted_archive(&self, path: &str) -> Result<Option<&[u8]>, Error> {
        let path = archive::normalize(path)?;
        Ok(self
            .changes
            .get(&path)
            .filter(|change| {
                change.staged
                    && change
                        .sources
                        .iter()
                        .any(|source| source.operation == "mounts")
            })
            .map(|change| change.bytes.as_slice()))
    }
}

pub(super) fn new_entry(path: &str, change: Change) -> NewEntry {
    match change.storage {
        Some(storage) => NewEntry::Binary {
            bytes: change.bytes,
            storage,
        },
        None => staged_entry(path, change.bytes),
    }
}

fn staged_entry(path: &str, bytes: Vec<u8>) -> NewEntry {
    if let Some(header) = bytes.first_chunk::<16>()
        && header.starts_with(b"RSC7")
    {
        let [_, _, sys, gfx] = header.as_chunks::<4>().0 else {
            unreachable!()
        };
        return NewEntry::Resource {
            system: u32::from_le_bytes(*sys),
            graphics: u32::from_le_bytes(*gfx),
            bytes,
        };
    }
    if path.ends_with(".rpf") {
        return NewEntry::Archive(Arc::from(bytes));
    }
    let storage = if path.ends_with(".awc") || path.ends_with(".bik") {
        Storage::RAW
    } else {
        Storage::NG_DEFLATE
    };
    NewEntry::Binary { bytes, storage }
}
