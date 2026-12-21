use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

use rage::zip::{CompressionMethod, ZipWriter};
use serde_json::Value;

use super::{Result, files::walk_files};

pub fn pack(dir: &Path, out: &Path) -> Result<PathBuf> {
    let raw: Value = serde_json::from_str(
        fs::read_to_string(dir.join("kit.json"))?.trim_start_matches('\u{feff}'),
    )?;
    let name: String = raw
        .get("name")
        .and_then(|name| name.as_str().or_else(|| name.get("zh_CN")?.as_str()))
        .ok_or_else(|| std::io::Error::other("kit.json 缺少名称"))?
        .chars()
        .filter(|c| !c.is_whitespace() && !r#"\/:*?"<>|（）()"#.contains(*c))
        .collect();
    if name.is_empty() {
        return Err("清理后的 kit 名称为空".into());
    }
    let version = raw.get("version").filter(|v| !v.is_null()).map_or_else(
        || "1".into(),
        |v| v.as_str().map_or_else(|| v.to_string(), str::to_owned),
    );
    let filename = format!("{name}-v{version}.gtakit");
    if filename.contains(['/', '\\', ':', '\0']) {
        return Err("套件包文件名无效".into());
    }
    let target = out.join(filename);
    pack_to(dir, &target, None)?;
    Ok(target)
}

pub fn pack_to(dir: &Path, target: &Path, auto_install: Option<bool>) -> Result<()> {
    let out = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(out)?;
    if out.canonicalize()?.starts_with(dir.canonicalize()?) {
        return Err("输出包位于组件源目录中".into());
    }
    let mut files = walk_files(dir)?;
    files.retain(|name| name != engine::kit::IMPORTED_FILE);
    files.sort_by(|a, b| {
        (a != "kit.json")
            .cmp(&(b != "kit.json"))
            .then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
    });
    let mut scratch = tempfile::NamedTempFile::new_in(out)?;
    let mut zip = ZipWriter::new(scratch.as_file_mut());
    zip.set_deflate_level(9);
    for name in files {
        if name == "kit.json"
            && let Some(flag) = auto_install
        {
            let mut raw: Value = serde_json::from_str(
                fs::read_to_string(dir.join("kit.json"))?.trim_start_matches('\u{feff}'),
            )?;
            raw.as_object_mut()
                .ok_or("kit.json 应为对象")?
                .insert("autoInstall".into(), flag.into());
            let bytes = serde_json::to_vec_pretty(&raw)?;
            zip.write_entry_from_reader(&name, CompressionMethod::Deflate, &mut bytes.as_slice())?;
            continue;
        }
        let mut source = File::open(dir.join(&name))?;
        let method = if source.metadata()?.len() >= 64 * 1024 * 1024 {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflate
        };
        zip.write_entry_from_reader(&name, method, &mut source)?;
    }
    zip.finish()?.sync_all()?;
    scratch.persist(target).map_err(|err| err.error)?;
    Ok(())
}
