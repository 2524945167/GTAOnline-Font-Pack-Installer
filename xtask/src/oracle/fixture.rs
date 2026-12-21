use std::{
    collections::HashSet,
    env, fs, io,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Config, Error, Request, at, read_json};

const TEMP_PARENT: &str = "D:/AI-Outputs/_tmp";
const RUN_MARKER: &str = ".rust-oracle-run";
const ARCHIVES: [(&str, &str); 3] = [
    ("update.rpf", "update/update.rpf"),
    ("update2.rpf", "update/update2.rpf"),
    ("rpf.cache", "rpf.cache"),
];

#[derive(Deserialize)]
struct SourceState {
    backup: Value,
    #[serde(default)]
    params: Value,
}

pub(super) fn prepare(
    config: &Config,
    request: &Request,
    home: &Path,
    game: &Path,
) -> Result<(), Error> {
    let source = &config.installer_home;
    let backup = home.join("backup");
    at(&backup, fs::create_dir_all(&backup))?;
    let dlc = game.join("update/x64/dlcpacks");
    at(&dlc, fs::create_dir_all(&dlc))?;
    copy_kits(source, &home.join("kits"), request)?;
    if request.kits.iter().any(|id| id == "base-custom") || !request.requested_kits_only {
        copy_custom_font_inputs(source, &home.join("kits"), &backup)?;
    }
    for name in ["features.json", "settings.json"] {
        copy(&source.join(name), &home.join(name))?;
    }
    for (name, relative) in ARCHIVES {
        let original = source.join("backup").join(name);
        // The CLI may refresh its backup even when composing with --out.
        copy(&original, &backup.join(name))?;
        copy(&original, &game.join(relative))?;
    }
    for name in ["GTA5_Enhanced.exe", "common.rpf"] {
        copy(&config.game.join(name), &game.join(name))?;
    }
    copy_x64_donors(&config.game, game)?;
    copy_dlc_donors(&config.game, game)?;
    let state_path = source.join("backup/state.json");
    require_file(&state_path)?;
    let state: SourceState = read_json(&state_path)?;
    let destination = backup.join("state.json");
    let bytes = serde_json::to_vec(&json!({
        "backup": state.backup,
        "params": state.params,
        "gameDir": game,
    }))
    .map_err(|source| Error::Json {
        path: destination.clone(),
        source,
    })?;
    at(&destination, fs::write(&destination, bytes))
}

fn copy_kits(source: &Path, destination: &Path, request: &Request) -> Result<(), Error> {
    let kits = source.join("kits");
    if !request.requested_kits_only {
        return copy_tree(&kits, destination);
    }
    at(destination, fs::create_dir(destination))?;
    let mut needed = request
        .kits
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    copy_selected_kits(&kits, destination, &mut needed)?;
    if !needed.is_empty() {
        let mut missing: Vec<_> = needed.into_iter().collect();
        missing.sort_unstable();
        return Err(Error::Invalid(format!("找不到 kit {}", missing.join(", "))));
    }
    Ok(())
}

fn copy_custom_font_inputs(source: &Path, kits: &Path, backup: &Path) -> Result<(), Error> {
    for donor in ["base", "base-gta6"] {
        let relative = format!("base/{donor}/data");
        let from = source.join("kits").join(&relative);
        let to = kits.join(relative);
        if from.is_dir() && !to.exists() {
            copy_tree(&from, &to)?;
        }
    }
    let imported = source.join("backup/font-imports");
    if imported.exists() {
        copy_tree(&imported, &backup.join("font-imports"))?;
    }
    Ok(())
}

fn copy_x64_donors(source: &Path, game: &Path) -> Result<(), Error> {
    if let Some(names) = env::var_os("RUST_ORACLE_X64_DONORS") {
        for name in names.to_string_lossy().split(',') {
            let name = name.trim().to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            if !matches!(
                name.as_bytes(),
                [b'x', b'6', b'4', b'a'..=b'z', b'.', b'r', b'p', b'f']
            ) {
                return Err(Error::Invalid(format!("无效的 x64 原版归档名称：{name}")));
            }
            copy(&source.join(&name), &game.join(&name))?;
        }
    }
    Ok(())
}

fn copy_dlc_donors(source: &Path, game: &Path) -> Result<(), Error> {
    let Some(names) = env::var_os("RUST_ORACLE_DLC_DONORS") else {
        return Ok(());
    };
    for raw in names.to_string_lossy().split(',') {
        let entry = raw.trim().to_ascii_lowercase();
        if entry.is_empty() {
            continue;
        }
        let (pack, present_only) = match entry.strip_suffix(":present") {
            Some(p) => (p, true),
            None => (entry.as_str(), false),
        };
        if pack.is_empty()
            || !pack
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(Error::Invalid(format!("无效的 DLC 名称：{entry}")));
        }
        let rel = PathBuf::from("update/x64/dlcpacks").join(pack);
        let dst_dir = game.join(&rel);
        at(&dst_dir, fs::create_dir_all(&dst_dir))?;
        let src_file = source.join(&rel).join("dlc.rpf");
        let dst_file = dst_dir.join("dlc.rpf");
        if present_only {
            require_file(&src_file)?;
            at(&dst_file, fs::write(&dst_file, []))?;
        } else {
            copy(&src_file, &dst_file)?;
        }
    }
    Ok(())
}

fn copy_selected_kits(
    source: &Path,
    destination: &Path,
    needed: &mut HashSet<&str>,
) -> Result<(), Error> {
    #[derive(Deserialize)]
    struct KitId {
        id: String,
    }

    require_directory(source)?;
    let manifest = source.join("kit.json");
    match fs::symlink_metadata(&manifest) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        result => {
            at(&manifest, result)?;
            require_file(&manifest)?;
            let kit: KitId = read_json(&manifest)?;
            if needed.remove(kit.id.as_str()) {
                copy_tree(source, destination)?;
            }
            return Ok(());
        }
    }
    for entry in at(source, fs::read_dir(source))? {
        let entry = at(source, entry)?;
        let path = entry.path();
        if ordinary_metadata(&path)?.is_dir() {
            copy_selected_kits(&path, &destination.join(entry.file_name()), needed)?;
        }
    }
    Ok(())
}

pub(super) fn new_run(root: &Path) -> Result<PathBuf, Error> {
    validate_root(root)?;
    at(root, fs::create_dir_all(root))?;
    require_directory(root)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| Error::Invalid(format!("系统时间早于 Unix 纪元 {error}")))?;
    let id = format!("run-{}-{}", std::process::id(), now.as_nanos());
    let directory = root.join(&id);
    at(&directory, fs::create_dir(&directory))?;
    let marker = directory.join(RUN_MARKER);
    at(&marker, fs::write(&marker, id))?;
    Ok(directory)
}

pub(super) fn clean(root: &Path, id: &str) -> Result<(), Error> {
    validate_root(root)?;
    let valid_id = id
        .strip_prefix("run-")
        .and_then(|suffix| suffix.split_once('-'))
        .is_some_and(|(pid, time)| {
            [pid, time]
                .into_iter()
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        });
    if !valid_id {
        return Err(Error::Invalid(format!("无效的对照运行目录名 {id}")));
    }
    let directory = root.join(id);
    require_directory(&directory)?;
    let marker = directory.join(RUN_MARKER);
    require_file(&marker)?;
    if at(&marker, fs::read_to_string(&marker))? != id {
        return Err(Error::Invalid(format!(
            "对照运行标记不匹配 {}",
            directory.display()
        )));
    }
    check_tree(&directory)?;
    at(&directory, fs::remove_dir_all(&directory))
}

fn validate_root(root: &Path) -> Result<(), Error> {
    let parent = Path::new(TEMP_PARENT);
    let allowed = root
        .strip_prefix(parent)
        .ok()
        .and_then(|relative| {
            let mut parts = relative.components();
            match parts.next() {
                Some(Component::Normal(name)) => Some(
                    name.to_str().is_some_and(|name| name.starts_with("rust-"))
                        && parts.all(|part| matches!(part, Component::Normal(_))),
                ),
                _ => None,
            }
        })
        .unwrap_or(false);
    if !allowed {
        return Err(Error::Invalid(format!(
            "对照临时根目录须位于 {TEMP_PARENT}/rust-* 下，当前为 {}",
            root.display()
        )));
    }
    for ancestor in root.ancestors().filter(|path| path.has_root()) {
        match fs::symlink_metadata(ancestor) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => {
                let metadata = at(ancestor, result)?;
                if !metadata.is_dir() || is_reparse_point(&metadata) {
                    return Err(Error::Invalid(format!(
                        "不是普通目录 {}",
                        ancestor.display()
                    )));
                }
            }
        }
    }
    Ok(())
}

fn check_tree(directory: &Path) -> Result<(), Error> {
    for entry in at(directory, fs::read_dir(directory))? {
        let path = at(directory, entry)?.path();
        let metadata = ordinary_metadata(&path)?;
        if metadata.is_dir() {
            check_tree(&path)?;
        }
    }
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), Error> {
    require_directory(source)?;
    at(destination, fs::create_dir_all(destination))?;
    for entry in at(source, fs::read_dir(source))? {
        let entry = at(source, entry)?;
        let path = entry.path();
        let target = destination.join(entry.file_name());
        if ordinary_metadata(&path)?.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            copy(&path, &target)?;
        }
    }
    Ok(())
}

fn copy(source: &Path, destination: &Path) -> Result<(), Error> {
    require_file(source)?;
    at(destination, fs::copy(source, destination)).map(|_| ())
}

fn require_directory(path: &Path) -> Result<(), Error> {
    if ordinary_metadata(path)?.is_dir() {
        return Ok(());
    }
    Err(Error::Invalid(format!("不是目录 {}", path.display())))
}

pub(super) fn require_file(path: &Path) -> Result<(), Error> {
    if ordinary_metadata(path)?.is_file() {
        return Ok(());
    }
    Err(Error::Invalid(format!("不是文件 {}", path.display())))
}

fn ordinary_metadata(path: &Path) -> Result<fs::Metadata, Error> {
    let metadata = at(path, fs::symlink_metadata(path))?;
    if is_reparse_point(&metadata) {
        return Err(Error::Invalid(format!("发现重解析点 {}", path.display())));
    }
    Ok(metadata)
}

pub(crate) fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}
