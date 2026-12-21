//! Byte workspace backed by read-only RPF archives.

mod archive;
mod binary;
mod layers;
pub(crate) use archive::ArchiveInputs;
pub use archive::{game_archives, normalize as normalize_game_path, split as split_game_path};

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use rage::{
    crypto::NgKeys,
    rpf::{self, Archive, ChangeSet, EntryKind, NewEntry, Storage},
};

use crate::ops::Error;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    pub operation: &'static str,
    pub kits: Vec<String>,
}

struct Change {
    bytes: Vec<u8>,
    staged: bool,
    last: bool,
    storage: Option<Storage>,
    sources: Vec<Source>,
}

pub struct Vfs<'a> {
    originals: BTreeMap<&'a str, &'a Archive>,
    changes: BTreeMap<String, Change>,
    keys: Option<Arc<NgKeys>>,
    disk: Option<&'a ArchiveInputs>,
    priorities: BTreeMap<String, (u64, String)>,
    notes: Vec<String>,
}

impl<'a> Vfs<'a> {
    pub fn new(originals: impl IntoIterator<Item = (&'a str, &'a Archive)>) -> Self {
        Self {
            originals: originals.into_iter().collect(),
            changes: BTreeMap::new(),
            keys: None,
            disk: None,
            priorities: BTreeMap::new(),
            notes: Vec::new(),
        }
    }

    pub fn with_keys(mut self, keys: Arc<NgKeys>) -> Self {
        self.keys = Some(keys);
        self
    }

    pub fn keys(&self) -> Option<Arc<NgKeys>> {
        self.keys.as_ref().map(Arc::clone)
    }

    pub fn exists_in_original(&self, path: &str) -> Result<bool, Error> {
        let path = archive::normalize(path)?;
        Ok(self.original(&path).is_some())
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, Error> {
        let path = archive::normalize(path)?;
        if let Some(change) = self.changes.get(&path) {
            return Ok(change.bytes.clone());
        }
        if let Some(bytes) = self.read_replaced(&path)? {
            return Ok(bytes);
        }
        self.original(&path)
            .ok_or(Error::Missing(path))?
            .read()
            .map_err(Into::into)
    }

    pub fn read_original(&self, path: &str) -> Result<Option<Vec<u8>>, Error> {
        let path = archive::normalize(path)?;
        self.original(&path)
            .map(rpf::EntryRef::read)
            .transpose()
            .map_err(Into::into)
    }

    pub fn read_original_resource(&self, path: &str) -> Result<(Vec<u8>, u32, u32), Error> {
        let norm = archive::normalize(path)?;
        if self.changes.contains_key(&norm) {
            return Err(Error::Invalid(format!("资源已被替换或修改：{path}")));
        }
        let entry = self
            .original(&norm)
            .ok_or_else(|| Error::Invalid(format!("{path} 不是原版资源")))?;
        let EntryKind::Resource {
            system, graphics, ..
        } = entry.entry().kind()
        else {
            return Err(Error::Invalid(format!("{path} 不是原版资源")));
        };
        Ok((entry.read()?, system, graphics))
    }

    pub fn is_staged(&self, path: &str) -> Result<bool, Error> {
        let norm = archive::normalize(path)?;
        Ok(self.changes.get(&norm).is_some_and(|c| c.staged))
    }

    pub fn list_paths(&self, root: &str, prefix: &str) -> Vec<String> {
        let prefix_norm = prefix.replace('\\', "/").to_lowercase();
        let mut out = BTreeSet::new();
        if let Ok(archive) = self.original_archive(root) {
            for entry in archive.entries() {
                if matches!(entry.entry().kind(), EntryKind::Directory { .. }) {
                    continue;
                }
                let full = format!("{root}/{}", entry.entry().path());
                if full.starts_with(&prefix_norm) {
                    out.insert(full);
                }
            }
        }
        for key in self.changes.keys() {
            if key.starts_with(&prefix_norm) {
                out.insert(key.clone());
            }
        }
        out.into_iter().collect()
    }

    pub fn staged_paths(&self, prefix: &str) -> Vec<String> {
        let prefix_norm = prefix.replace('\\', "/").to_lowercase();
        self.changes
            .iter()
            .filter(|(k, c)| c.staged && k.starts_with(&prefix_norm))
            .map(|(k, _)| k.clone())
            .collect()
    }

    pub fn original_direct_children(
        &self,
        archive_path: &str,
    ) -> Result<Vec<(String, EntryKind, Vec<u8>)>, Error> {
        let norm = archive::normalize(archive_path)?;
        let (root, _) = archive::split(&norm).ok_or_else(|| Error::Missing(norm.clone()))?;
        let archive = self.original_archive(root)?;
        let target_prefix = format!("{norm}/");
        let mut children = Vec::new();
        for entry in archive.entries() {
            if matches!(entry.entry().kind(), EntryKind::Directory { .. }) {
                continue;
            }
            let full = format!("{root}/{}", entry.entry().path());
            if let Some(rest) = full.strip_prefix(&target_prefix)
                && !rest.contains('/')
            {
                children.push((
                    entry.entry().name().to_string(),
                    entry.entry().kind(),
                    entry.read()?,
                ));
            }
        }
        Ok(children)
    }

    fn original(&self, path: &str) -> Option<rpf::EntryRef<'_>> {
        let (root, relative) = archive::split(path)?;
        self.original_archive(root).ok()?.find(relative)
    }

    pub fn edit(&mut self, path: &str, bytes: Vec<u8>, source: Source) -> Result<(), Error> {
        let path = write_path(path)?;
        if let Some(existing) = self.changes.get(&path)
            && !existing.sources.contains(&source)
        {
            if !self.outranks(&path, &source)? {
                return Ok(());
            }
            if let Some(existing) = self.changes.get_mut(&path) {
                existing.sources.clear();
            }
        }
        self.amend(&path, bytes, source)
    }

    pub(crate) fn amend(
        &mut self,
        path: &str,
        bytes: Vec<u8>,
        source: Source,
    ) -> Result<(), Error> {
        let path = write_path(path)?;
        if !self.changes.contains_key(&path)
            && self.original(&path).is_none()
            && self.read_replaced(&path)?.is_none()
        {
            return Err(Error::Missing(path));
        }
        if let Some(change) = self.changes.get_mut(&path) {
            change.bytes = bytes;
            change.sources.push(source);
        } else {
            self.changes.insert(
                path,
                Change {
                    bytes,
                    staged: false,
                    last: false,
                    storage: None,
                    sources: vec![source],
                },
            );
        }
        Ok(())
    }

    pub fn replace(&mut self, path: &str, bytes: Vec<u8>, source: Source) -> Result<(), Error> {
        let path = write_path(path)?;
        let original = self
            .original(&path)
            .ok_or_else(|| Error::Missing(path.clone()))?;
        let nested = original.nested().is_some();
        self.place(path, bytes, source, nested, false).map(drop)
    }

    pub fn stage(&mut self, path: &str, bytes: Vec<u8>, source: Source) -> Result<(), Error> {
        let path = write_path(path)?;
        self.place(path, bytes, source, true, false).map(drop)
    }

    pub fn stage_last(&mut self, path: &str, bytes: Vec<u8>, source: Source) -> Result<(), Error> {
        let path = write_path(path)?;
        self.place(path, bytes, source, true, true).map(drop)
    }

    fn place(
        &mut self,
        path: String,
        bytes: Vec<u8>,
        source: Source,
        staged: bool,
        last: bool,
    ) -> Result<bool, Error> {
        if let Some(existing) = self.changes.get_mut(&path) {
            let tree_override = source.operation == "files"
                && existing.staged
                && existing
                    .sources
                    .iter()
                    .all(|old| old.operation == "trees" && old.kits == source.kits);
            if tree_override {
                existing.bytes = bytes;
                existing.last |= last;
                existing.sources.push(source);
                return Ok(true);
            }
            if !self.outranks(&path, &source)? {
                return Ok(false);
            }
        }
        self.changes.insert(
            path,
            Change {
                bytes,
                staged,
                last,
                storage: None,
                sources: vec![source],
            },
        );
        Ok(true)
    }

    pub(crate) fn needs_update_marker(&self) -> bool {
        self.changes.is_empty()
            || self
                .changes
                .keys()
                .any(|path| path.starts_with("update.rpf/"))
    }

    pub(crate) fn into_changes(mut self) -> Result<ArchiveChanges, Error> {
        let changed = self
            .changes
            .iter()
            .filter(|(_, c)| c.sources.iter().any(|s| s.operation != "marker"))
            .map(|(path, c)| {
                let kind = if self.original(path).is_none() {
                    "added"
                } else if c.staged || c.sources.iter().any(|s| s.operation == "replaceFiles") {
                    "replaced"
                } else {
                    "modified"
                };
                (path.clone(), kind)
            })
            .collect();
        self.fold_nested()?;
        let mut archive_changes = BTreeMap::<String, ChangeSet>::new();
        let mut sources = BTreeMap::new();
        for (path, change) in self.changes {
            let (root, relative) =
                archive::split(&path).ok_or_else(|| Error::Missing(path.clone()))?;
            let output = archive_changes.entry(root.into()).or_default();
            let last = change.last;
            let change_sources = change.sources.clone();
            if change.staged {
                output.put(relative, binary::new_entry(&path, change))?;
            } else {
                output.edit(relative, change.bytes)?;
            }
            if last {
                output.store_last(relative)?;
            }
            sources.insert(path, change_sources);
        }
        Ok(ArchiveChanges {
            archives: archive_changes,
            changed,
            sources,
            notes: self.notes,
        })
    }
}

pub(crate) struct ArchiveChanges {
    pub changed: BTreeMap<String, &'static str>,
    pub archives: BTreeMap<String, ChangeSet>,
    pub sources: BTreeMap<String, Vec<Source>>,
    pub notes: Vec<String>,
}

fn write_path(path: &str) -> Result<String, Error> {
    let path = archive::normalize(path)?;
    archive::split(&path)
        .filter(|(_, relative)| !relative.is_empty())
        .ok_or_else(|| Error::Missing(path.clone()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previously_protected_paths_can_be_staged() {
        let mut vfs = Vfs::new([]);
        for path in [
            "update.rpf/common/data/dlclist.xml",
            "update2.rpf/common/water.xml",
            "update.rpf/visualsettings.dat",
            "update.rpf/content.xml",
            "update.rpf/nested.rpf/script.ysc",
            "x64/levels/test.rpf/data.txt",
        ] {
            let src = Source {
                operation: "files",
                kits: vec!["test".into()],
            };
            vfs.stage(path, vec![1], src).unwrap();
            assert_eq!(vfs.read(path).unwrap(), [1]);
        }
        assert!(
            vfs.into_changes()
                .unwrap()
                .archives
                .contains_key("x64/levels/test.rpf")
        );
    }
}
