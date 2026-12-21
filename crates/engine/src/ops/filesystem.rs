use std::{
    fs,
    path::{Path, PathBuf},
};

use rage::text::SkipPatterns;

use super::{Error, Result};

pub fn tree_files(root: &Path, skip: &[String]) -> Result<Vec<(String, PathBuf)>> {
    let filter = SkipPatterns::new(skip)?;
    let mut files = Vec::new();
    visit(root, root, &filter, &mut files)?;
    Ok(files)
}

fn visit(
    root: &Path,
    directory: &Path,
    skip: &SkipPatterns,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    let mut entries = file_result(directory, fs::read_dir(directory))?
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|source| file_error(directory, source))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let kind = file_result(&path, entry.file_type())?;
        if kind.is_symlink() {
            return Err(Error::Invalid(format!(
                "kit 目录含链接：{}",
                path.display()
            )));
        }
        if kind.is_dir() {
            visit(root, &path, skip, files)?;
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| Error::Invalid(error.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            if !skip.matches(&relative) {
                files.push((relative, path));
            }
        }
    }
    Ok(())
}

fn file_error(path: &Path, source: std::io::Error) -> Error {
    Error::File {
        path: path.display().to_string(),
        source,
    }
}

fn file_result<T>(path: &Path, result: std::io::Result<T>) -> Result<T> {
    result.map_err(|source| file_error(path, source))
}
