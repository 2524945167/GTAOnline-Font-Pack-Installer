use std::{
    fs,
    path::{Path, PathBuf},
};

use rage::rpf::EntryKind;
use regex::RegexBuilder;

use crate::{Result, invalid, keys::KeySource};

pub fn extract(keys: &KeySource, path: &Path, out: &Path, pattern: &str) -> Result<Vec<PathBuf>> {
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map_err(|err| invalid(format!("匹配表达式无效：{err}")))?;
    let archive = super::open(path, keys)?;
    let root = out.join(archive.root().name());
    let mut written = Vec::new();
    for item in archive.entries() {
        let entry = item.entry();
        if matches!(entry.kind(), EntryKind::Directory { .. })
            || !regex.is_match(super::local_path(item))
        {
            continue;
        }
        let bytes = item.read()?;
        if matches!(entry.kind(), EntryKind::Resource { .. }) && !bytes.starts_with(b"RSC7") {
            return Err(invalid(format!("{} 缺少明文 RSC7 头", entry.path())));
        }
        let file = update::resolve_home_path(&root, &item.original_path())?;
        let parent = file.parent().ok_or_else(|| invalid("无法确定提取目录"))?;
        fs::create_dir_all(parent)?;
        let mut scratch = tempfile::NamedTempFile::new_in(parent)?;
        std::io::Write::write_all(&mut scratch, &bytes)?;
        scratch.persist(&file).map_err(|err| err.error)?;
        written.push(file);
    }
    Ok(written)
}
