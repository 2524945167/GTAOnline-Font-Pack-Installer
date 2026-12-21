use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use engine::ops::{Ctx, Error, Result};
use rage::{
    crypto::NgKeys,
    rpf::{Archive, ChangeSet, EntryKind, EntryRef, NewEntry, WriteOptions, normalize_path},
    rsc::{self, YmapLights},
};

pub struct Sources {
    pub keys: Arc<NgKeys>,
    pub x64: Vec<PathBuf>,
    dlc: Vec<PathBuf>,
}

impl Sources {
    pub fn new(game: &Path, keys: Arc<NgKeys>) -> Result<Self> {
        let x64 = read_dir(game)?
            .into_iter()
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        matches!(
                            name.to_ascii_lowercase().as_bytes(),
                            [b'x', b'6', b'4', b'a'..=b'z', b'.', b'r', b'p', b'f']
                        )
                    })
            })
            .collect();
        let dlc = read_dir(&game.join("update/x64/dlcpacks"))?;
        Ok(Self { keys, x64, dlc })
    }

    pub fn open(&self, path: &Path) -> Result<Archive> {
        Ok(Archive::open(path, Arc::clone(&self.keys))?)
    }

    pub fn walk(
        &self,
        cx: &mut Ctx<'_, '_>,
        lod: &HashSet<String>,
        mut visit: impl FnMut(&Archive, &str) -> Result<Option<ChangeSet>>,
    ) -> Result<()> {
        let update = cx.original_archive("update.rpf")?;
        let mut pending = Vec::new();
        let mut seen = HashSet::new();
        for node in update.archives().skip(1) {
            let path = format!("update.rpf/{}", node.path());
            if !lod.contains(&path)
                && seen.insert(path.clone())
                && let Some(changes) = visit(update, node.path())?
                && depth(&path) <= 2
            {
                pending.push((
                    path,
                    repack_inner(update, node.path(), &changes, &self.keys)?,
                ));
            }
        }
        for (file, prefix) in self.external() {
            let Ok(archive) = self.open(&file) else {
                continue;
            };
            for node in archive.archives().skip(1) {
                let path = normalize_path(&format!("{prefix}/{}", node.path()))?;
                if lod.contains(&path) || cx.has_original(&path)? || !seen.insert(path.clone()) {
                    continue;
                }
                if let Some(changes) = visit(&archive, node.path())?
                    && depth(&path) <= 2
                {
                    pending.push((
                        path,
                        repack_inner(&archive, node.path(), &changes, &self.keys)?,
                    ));
                }
            }
        }
        for (path, bytes) in pending {
            cx.stage(&path, bytes)?;
        }
        Ok(())
    }

    fn external(&self) -> impl Iterator<Item = (PathBuf, String)> + '_ {
        self.x64
            .iter()
            .map(|file| (file.clone(), "update.rpf/x64".into()))
            .chain(self.dlc.iter().filter_map(|pack| {
                let name = pack.file_name()?.to_str()?;
                Some((pack.join("dlc.rpf"), format!("update.rpf/dlc_patch/{name}")))
            }))
    }
}

pub fn maps<'a>(archive: &'a Archive, owner: &'a str) -> impl Iterator<Item = EntryRef<'a>> + 'a {
    archive.entries_in(owner).filter(|entry| {
        entry.entry().name().to_ascii_lowercase().ends_with(".ymap")
            && matches!(entry.entry().kind(), EntryKind::Resource { .. })
    })
}

pub fn read_map(entry: EntryRef<'_>) -> Result<YmapLights> {
    let (system, graphics) = flags(entry)?;
    YmapLights::parse(&entry.read_stored()?, system, graphics)
        .map_err(|err| format_error(entry, err))
}

pub fn format_error(entry: EntryRef<'_>, error: rsc::Error) -> Error {
    Error::Invalid(format!("lightStyle：{}：{error}", entry.entry().path()))
}

pub fn resource(entry: EntryRef<'_>, bytes: Vec<u8>) -> Result<NewEntry> {
    let (system, graphics) = flags(entry)?;
    Ok(NewEntry::Resource {
        bytes,
        system,
        graphics,
    })
}

pub fn flags(entry: EntryRef<'_>) -> Result<(u32, u32)> {
    match entry.entry().kind() {
        EntryKind::Resource {
            system, graphics, ..
        } => Ok((system, graphics)),
        _ => Err(Error::Invalid(format!(
            "lightStyle：{} 不是资源",
            entry.entry().path()
        ))),
    }
}

pub fn relative<'a>(entry: EntryRef<'a>) -> &'a str {
    let path = entry.entry().path();
    let owner = entry.owner().path();
    if owner.is_empty() {
        path
    } else {
        &path[owner.len() + 1..]
    }
}

pub fn repack_inner(
    archive: &Archive,
    path: &str,
    changes: &ChangeSet,
    keys: &Arc<NgKeys>,
) -> Result<Vec<u8>> {
    let entry = archive
        .find(path)
        .ok_or_else(|| Error::Missing(path.into()))?;
    let source = Archive::from_bytes(
        Arc::from(entry.read_stored()?),
        entry.entry().name(),
        Arc::clone(keys),
    )?;
    Ok(source.rewrite_to_bytes(changes, WriteOptions::default())?)
}

fn depth(path: &str) -> usize {
    path.split('/')
        .filter(|part| part.ends_with(".rpf"))
        .count()
}

fn read_dir(path: &Path) -> Result<Vec<PathBuf>> {
    let error = |source| Error::File {
        path: path.display().to_string(),
        source,
    };
    let mut entries = fs::read_dir(path)
        .map_err(error)?
        .map(|entry| entry.map(|entry| entry.path()).map_err(error))
        .collect::<Result<Vec<_>>>()?;
    entries.sort_by_cached_key(|path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
    });
    Ok(entries)
}
