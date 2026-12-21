use std::{collections::BTreeSet, fs, path::PathBuf, sync::Arc};

use rage::{
    crypto::NgKeys,
    rpf::{Archive, EntryKind},
};

use super::{Command, Options};
use crate::{Result, invalid};

pub struct Asset {
    pub path: String,
    pub data: Vec<u8>,
    pub resource_flags: Option<(u32, u32)>,
}

impl Asset {
    pub fn pack(&self, container: &str) -> Option<&str> {
        let (_, rest) = self.path.split_once(container)?;
        rest.split_once('/').map(|(name, _)| name)
    }

    pub fn meta_rank(&self) -> u8 {
        if self.path.starts_with("update/update.rpf/dlc_patch/") {
            3
        } else if self.path.contains("/dlcpacks/") {
            2
        } else {
            u8::from(self.path.starts_with("update/update.rpf/"))
        }
    }
}

pub struct Assets {
    files: Vec<Asset>,
    pub patch_dirs: BTreeSet<String>,
}

impl Assets {
    pub fn read(options: &Options<'_>, command: Command, keys: Arc<NgKeys>) -> Result<Self> {
        let mut files = Vec::new();
        let mut patch_dirs = BTreeSet::new();
        for (path, logical) in roots(options)? {
            let name = logical.rsplit('/').next().unwrap_or_default();
            let archive =
                Archive::open_filtered(&path, name, Arc::clone(&keys), nested_asset_archive)
                    .map_err(|e| invalid(format!("{}：{e}", path.display())))?;
            for entry in archive.entries() {
                let item = entry.entry();
                if logical == "update/update.rpf"
                    && let Some(pack) = item.path().strip_prefix("dlc_patch/")
                    && !pack.contains('/')
                    && matches!(item.kind(), EntryKind::Directory { .. })
                {
                    patch_dirs.insert(pack.to_owned());
                }
                if !selected(item.path(), command)
                    || matches!(item.kind(), EntryKind::Directory { .. })
                {
                    continue;
                }
                let path = format!("{logical}/{}", item.path());
                let data = entry.read().map_err(|e| invalid(format!("{path}：{e}")))?;
                let resource_flags = match item.kind() {
                    EntryKind::Resource {
                        system, graphics, ..
                    } => Some((system, graphics)),
                    _ => None,
                };
                files.push(Asset {
                    path,
                    data,
                    resource_flags,
                });
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self { files, patch_dirs })
    }

    pub fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Asset> {
        self.files
            .iter()
            .filter(move |asset| asset.path.rsplit('/').next() == Some(name))
    }

    /// Everything read, the copies in update.rpf after the originals they replace.
    pub fn newest_last(&self) -> Vec<&Asset> {
        let mut assets: Vec<_> = self.files.iter().collect();
        assets.sort_by_key(|asset| asset.path.starts_with("update/update.rpf/"));
        assets
    }

    pub fn ranked<'a>(&'a self, name: &'a str) -> Vec<&'a Asset> {
        let mut assets: Vec<_> = self.named(name).collect();
        assets.sort_by_key(|asset| asset.meta_rank());
        assets
    }

    pub fn vanilla<'a>(&'a self, name: &'a str) -> Result<&'a [u8]> {
        Ok(&self.vanilla_asset(name)?.data)
    }

    pub fn vanilla_asset<'a>(&'a self, name: &'a str) -> Result<&'a Asset> {
        self.named(name)
            .find(|asset| {
                asset.path.starts_with("update/update.rpf/") && asset.pack("/dlc_patch/").is_none()
            })
            .ok_or_else(|| invalid(format!("原版 update.rpf 缺少 {name}")))
    }
}

fn nested_asset_archive(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    name == "vehicle_paint_ramps.rpf"
        || name.starts_with("dlc")
        || ["american", "japanese", "korean", "chinese", "chinesesimp"]
            .iter()
            .any(|language| {
                name.strip_prefix(language)
                    .is_some_and(|suffix| matches!(suffix, ".rpf" | "_rel.rpf" | "dlc.rpf"))
            })
}

fn selected(path: &str, command: Command) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    match name {
        "vehicles.meta" | "global.gxt2" | "dlclist.xml" | "popgroups.ymt" => true,
        "dispatch.meta" | "vehiclemodelsets.meta" => {
            matches!(command, Command::Dispatch | Command::All)
        }
        "carvariations.meta" | "carvariations.ymt" | "handling.meta" => {
            command != Command::Dispatch
        }
        "mod_mnu.gxt2"
        | "carmodcols.ymt"
        | "carcols.ymt"
        | "carcols_gen9.meta"
        | "carmodcols_gen9.meta"
        | "vehicle_paint_ramps.ytd" => matches!(command, Command::Appearance | Command::All),
        _ => {
            command == Command::Weapons
                && path.contains("common/data/ai/")
                && name.contains("weapon")
        }
    }
}

fn roots(options: &Options<'_>) -> Result<Vec<(PathBuf, String)>> {
    let mut roots = Vec::new();
    for entry in fs::read_dir(options.game)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name == "common.rpf" || name.starts_with("x64") && name.ends_with(".rpf") {
            roots.push((entry.path(), name));
        }
    }
    for path in ["dlcpacks", "update/x64/dlcpacks"] {
        let dir = options.game.join(path);
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let pack = entry.file_name().to_string_lossy().to_ascii_lowercase();
            for file in fs::read_dir(entry.path())? {
                let file = file?;
                let name = file.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with("dlc") && name.ends_with(".rpf") && file.file_type()?.is_file()
                {
                    roots.push((file.path(), format!("{path}/{pack}/{name}")));
                }
            }
        }
    }
    for name in ["update.rpf", "update2.rpf"] {
        roots.push((options.vanilla.join(name), format!("update/{name}")));
    }
    Ok(roots)
}
