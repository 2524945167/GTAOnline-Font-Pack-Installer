use std::{
    fs::File,
    io::{Seek, SeekFrom, Write, copy},
    path::Path,
};

use rage::rpf::{Archive, Encryption};

use crate::{Result, invalid, keys::KeySource};

pub fn ngfix(keys: &KeySource, path: &Path, out: &Path) -> Result<Vec<String>> {
    if out.symlink_metadata().is_ok() {
        return Err(invalid(format!("输出文件已存在：{}", out.display())));
    }
    let keys = keys.load()?;
    let archive = Archive::open(path, keys.clone())?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    copy(&mut File::open(path)?, &mut output)?;
    let mut fixed = Vec::new();
    for node in archive
        .archives()
        .filter(|node| node.encryption() != Encryption::Ng)
    {
        let (offset, toc) = archive.encrypt_plain_toc(node.path())?;
        output.seek(SeekFrom::Start(offset))?;
        output.write_all(&toc)?;
        fixed.push(super::archive_path(&archive, node.path()));
    }
    output.as_file().sync_all()?;
    let checked = Archive::open_named(output.path(), archive.root().name(), keys)?;
    if checked.archives().count() != archive.archives().count()
        || checked.file_count() != archive.file_count()
        || checked
            .archives()
            .any(|node| node.encryption() != Encryption::Ng)
    {
        return Err(invalid("NG 副本回读失败"));
    }
    drop(checked);
    output.persist_noclobber(out).map_err(|err| err.error)?;
    Ok(fixed)
}
