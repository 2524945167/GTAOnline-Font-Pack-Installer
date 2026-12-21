use std::{
    cell::OnceCell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use rage::{
    crypto::NgKeys,
    rpf::{self, Archive},
};

use super::Vfs;
use crate::ops::Error;

type DiskArchives = BTreeMap<String, (PathBuf, OnceCell<Result<Archive, String>>)>;

pub(crate) struct ArchiveInputs {
    paths: DiskArchives,
    keys: Arc<NgKeys>,
}

impl ArchiveInputs {
    pub(crate) fn new(paths: BTreeMap<String, PathBuf>, keys: Arc<NgKeys>) -> Self {
        Self {
            paths: paths
                .into_iter()
                .map(|(name, path)| (name, (path, OnceCell::new())))
                .collect(),
            keys,
        }
    }

    pub(crate) fn stamp(&self, name: &str) -> Result<String, Error> {
        let (path, _) = self
            .paths
            .get(name)
            .ok_or_else(|| Error::Missing(name.into()))?;
        crate::baseline::FileIdentity::from_path(path)
            .map_err(|err| Error::Invalid(err.to_string()))?
            .map(crate::baseline::FileIdentity::to_stamp_string)
            .ok_or_else(|| Error::Missing(name.into()))
    }

    pub(crate) fn open(&self, name: &str) -> Result<&Archive, Error> {
        let (path, cell) = self
            .paths
            .get(name)
            .ok_or_else(|| Error::Missing(name.into()))?;
        cell.get_or_init(|| {
            let name = name.rsplit('/').next().unwrap_or(name);
            Archive::open_named(path, name, Arc::clone(&self.keys)).map_err(|err| err.to_string())
        })
        .as_ref()
        .map_err(|err| Error::Invalid(format!("{name}: {err}")))
    }
}

pub fn split(path: &str) -> Option<(&str, &str)> {
    path.match_indices('/').find_map(|(i, _)| {
        path[..i]
            .ends_with(".rpf")
            .then(|| (&path[..i], &path[i + 1..]))
    })
}

pub fn normalize(path: &str) -> Result<String, rpf::Error> {
    let path = rpf::normalize_path(path)?;
    if split(&path).is_some_and(|(outer, _)| outer.contains(':')) {
        return Err(rpf::Error::Format(format!(
            "归档必须使用游戏目录下的相对路径：{path}"
        )));
    }
    if path.starts_with("update/update.rpf/") || path.starts_with("update/update2.rpf/") {
        return Ok(path["update/".len()..].to_owned());
    }
    Ok(path)
}

pub fn game_archives(game: &Path) -> std::io::Result<BTreeMap<String, PathBuf>> {
    fn visit(
        dir: &Path,
        prefix: &str,
        results: &mut BTreeMap<String, PathBuf>,
    ) -> std::io::Result<()> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let kind = item.file_type()?;
            let name = format!(
                "{prefix}{}",
                item.file_name().to_string_lossy().to_lowercase()
            );
            // OpenIV keeps redirected copies in mods/; they are not the archives the game loads.
            if kind.is_dir() && !(prefix.is_empty() && matches!(name.as_str(), "mods" | "mods.off"))
            {
                visit(&item.path(), &format!("{name}/"), results)?;
            } else if kind.is_file() && name.ends_with(".rpf") {
                results.insert(name, item.path());
            }
        }
        Ok(())
    }
    let mut results = BTreeMap::new();
    visit(game, "", &mut results)?;
    Ok(results)
}

impl<'a> Vfs<'a> {
    pub(crate) fn with_archives(mut self, paths: &'a ArchiveInputs) -> Self {
        self.disk = Some(paths);
        self
    }

    pub(super) fn open_original(&self, name: &str) -> Result<&Archive, Error> {
        if let Some(archive) = self.originals.get(name) {
            return Ok(archive);
        }
        self.disk
            .ok_or_else(|| Error::Missing(name.into()))?
            .open(name)
    }
}
