//! Kit priority on competing whole-file writes, and changes inside an archive that a kit replaced.

use std::{cmp::Reverse, sync::Arc};

use rage::rpf::{Archive, ChangeSet, WriteOptions};

use super::{Change, Source, Vfs, binary::new_entry};
use crate::ops::Error;

impl Vfs<'_> {
    /// Kit id, priority and display name of every selected kit.
    pub fn with_priorities(
        mut self,
        kits: impl IntoIterator<Item = (String, u64, String)>,
    ) -> Self {
        self.priorities
            .extend(kits.into_iter().map(|(id, rank, name)| (id, (rank, name))));
        self
    }

    /// Carries notes made before the workspace existed, such as kit config overrides.
    pub fn with_notes(mut self, notes: Vec<String>) -> Self {
        self.notes.extend(notes);
        self
    }

    fn rank(&self, sources: &[Source]) -> u64 {
        sources
            .iter()
            .flat_map(|source| &source.kits)
            .filter_map(|kit| self.priorities.get(kit).map(|(rank, _)| *rank))
            .max()
            .unwrap_or(0)
    }

    /// Settles a whole-file write onto a path other kits already wrote: the higher priority wins
    /// and the loser is noted; equal priority stays a conflict.
    pub(super) fn outranks(&mut self, path: &str, after: &Source) -> Result<bool, Error> {
        let before = self.changes[path].sources.clone();
        let (old, new) = (self.rank(&before), self.rank(std::slice::from_ref(after)));
        if old == new {
            return Err(Error::Conflict {
                path: path.into(),
                before,
                after: after.clone(),
            });
        }
        let names = |sources: &[Source]| {
            let mut kits: Vec<_> = sources.iter().flat_map(|s| s.kits.iter()).collect();
            kits.dedup();
            kits.iter()
                .map(|kit| {
                    self.priorities
                        .get(*kit)
                        .map_or(kit.as_str(), |(_, name)| name)
                })
                .collect::<Vec<_>>()
                .join("、")
        };
        let (winner, loser) = if new > old {
            (names(std::slice::from_ref(after)), names(&before))
        } else {
            (names(&before), names(std::slice::from_ref(after)))
        };
        self.notes.push(format!(
            "[覆盖] {path}：以「{winner}」为准，「{loser}」的改动未生效"
        ));
        Ok(new > old)
    }

    /// The nearest changed archive that contains `path`, and `path` relative to it.
    pub(super) fn replaced_ancestor<'p>(&self, path: &'p str) -> Option<(&'p str, &'p str)> {
        path.match_indices('/')
            .rev()
            .map(|(at, _)| (&path[..at], &path[at + 1..]))
            .find(|(outer, _)| outer.ends_with(".rpf") && self.changes.contains_key(*outer))
    }

    fn open_changed(&self, outer: &str) -> Result<Archive, Error> {
        let name = outer.rsplit('/').next().unwrap_or(outer);
        let bytes = Arc::from(self.changes[outer].bytes.as_slice());
        Ok(Archive::from_bytes(bytes, name, self.keys.clone())?)
    }

    /// Reads a file from an archive a kit replaced, so later edits build on the replacement.
    pub(super) fn read_replaced(&self, path: &str) -> Result<Option<Vec<u8>>, Error> {
        let Some((outer, inner)) = self.replaced_ancestor(path) else {
            return Ok(None);
        };
        let archive = self.open_changed(outer)?;
        Ok(archive
            .find(inner)
            .map(rage::rpf::EntryRef::read)
            .transpose()?)
    }

    /// Writes changes that fall inside a replaced archive into that archive, innermost first.
    pub(super) fn fold_nested(&mut self) -> Result<(), Error> {
        let mut outers: Vec<String> = self
            .changes
            .keys()
            .filter_map(|path| {
                self.replaced_ancestor(path)
                    .map(|(outer, _)| outer.to_owned())
            })
            .collect();
        outers.sort_by_key(|outer| Reverse(outer.matches('/').count()));
        outers.dedup();
        for outer in outers {
            let prefix = format!("{outer}/");
            let inner: Vec<String> = self
                .changes
                .range(prefix.clone()..)
                .take_while(|(path, _)| path.starts_with(&prefix))
                .map(|(path, _)| path.clone())
                .collect();
            if inner.is_empty() {
                continue;
            }
            let archive = self.open_changed(&outer)?;
            let mut set = ChangeSet::default();
            let mut sources = Vec::new();
            for path in inner {
                let Some(change) = self.changes.remove(&path) else {
                    continue;
                };
                let relative = &path[prefix.len()..];
                let last = change.last;
                sources.extend(change.sources.iter().cloned());
                if change.staged || archive.find(relative).is_none() {
                    set.put(relative, new_entry(&path, change))?;
                } else {
                    set.edit(relative, change.bytes)?;
                }
                if last {
                    set.store_last(relative)?;
                }
            }
            let bytes = archive.rewrite_to_bytes(&set, WriteOptions::default())?;
            let Change {
                bytes: outer_bytes,
                sources: outer_sources,
                ..
            } = self
                .changes
                .get_mut(&outer)
                .ok_or_else(|| Error::Missing(outer.clone()))?;
            *outer_bytes = bytes;
            for source in sources {
                if !outer_sources.contains(&source) {
                    outer_sources.push(source);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rage::{
        crypto::NgKeys,
        rpf::{NewEntry, Storage},
    };

    use super::*;

    fn source(kit: &str) -> Source {
        Source {
            operation: "files",
            kits: vec![kit.into()],
        }
    }

    fn rpf(name: &str, files: Vec<(&str, NewEntry)>, keys: &Arc<NgKeys>) -> Vec<u8> {
        let mut empty: Vec<u8> = [0x5250_4637u32, 1, 16, 0, 0, 0x7fff_ff00, 1, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        empty.resize(512, 0);
        let archive = Archive::from_bytes(empty.into(), name, Arc::clone(keys)).unwrap();
        let mut set = ChangeSet::default();
        for (path, entry) in files {
            set.put(path, entry).unwrap();
        }
        archive
            .rewrite_to_bytes(&set, WriteOptions::default())
            .unwrap()
    }

    fn text(bytes: &[u8]) -> NewEntry {
        NewEntry::Binary {
            bytes: bytes.to_vec(),
            storage: Storage::RAW,
        }
    }

    #[test]
    fn imported_kit_wins_either_way_round() {
        for imported_first in [false, true] {
            let mut vfs = Vfs::new([]).with_priorities([("mine".to_owned(), 5, "我的".to_owned())]);
            let writes = [(vec![1], source("builtin")), (vec![2], source("mine"))];
            let order: Vec<_> = if imported_first {
                writes.into_iter().rev().collect()
            } else {
                writes.into()
            };
            for (bytes, from) in order {
                vfs.stage("update.rpf/x.txt", bytes, from).unwrap();
            }
            assert_eq!(vfs.read("update.rpf/x.txt").unwrap(), [2]);
            assert_eq!(vfs.notes.len(), 1);
            assert!(vfs.notes[0].contains("以「我的」为准，「builtin」"));
        }
    }

    #[test]
    fn edits_land_inside_a_replaced_archive() {
        let Ok(keys) = NgKeys::from_environment().map(Arc::new) else {
            return;
        };
        let inner = rpf(
            "inner.rpf",
            vec![("a.txt", text(b"old")), ("b.txt", text(b"b"))],
            &keys,
        );
        let root = rpf(
            "update.rpf",
            vec![("inner.rpf", NewEntry::Archive(inner.into()))],
            &keys,
        );
        let root = Archive::from_bytes(root.into(), "update.rpf", Arc::clone(&keys)).unwrap();
        let replacement = rpf(
            "inner.rpf",
            vec![("a.txt", text(b"new")), ("c.txt", text(b"c"))],
            &keys,
        );

        let mut vfs = Vfs::new([("update.rpf", &root)]).with_keys(Arc::clone(&keys));
        vfs.stage(
            "update.rpf/inner.rpf/a.txt",
            b"mine".to_vec(),
            source("mine"),
        )
        .unwrap();
        vfs.stage("update.rpf/inner.rpf", replacement, source("map"))
            .unwrap();
        assert_eq!(vfs.read("update.rpf/inner.rpf/c.txt").unwrap(), b"c");
        vfs.edit(
            "update.rpf/inner.rpf/c.txt",
            b"c2".to_vec(),
            source("tweak"),
        )
        .unwrap();

        let changes = vfs.into_changes().unwrap();
        let written = root
            .rewrite_to_bytes(&changes.archives["update.rpf"], WriteOptions::default())
            .unwrap();
        let written = Archive::from_bytes(written.into(), "update.rpf", keys).unwrap();
        let read = |path: &str| written.find(path).map(|entry| entry.read().unwrap());
        assert_eq!(read("inner.rpf/a.txt").unwrap(), b"mine");
        assert_eq!(read("inner.rpf/c.txt").unwrap(), b"c2");
        assert!(read("inner.rpf/b.txt").is_none());
        assert_eq!(changes.sources["update.rpf/inner.rpf"].len(), 3);
    }
}
