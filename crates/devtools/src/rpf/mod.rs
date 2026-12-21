mod check;
mod diff;
mod extract;
mod inspect;
mod ngfix;
mod verify_cache;

pub use check::check;
pub use diff::diff;
pub use extract::extract;
pub use inspect::inspect;
pub use ngfix::ngfix;
pub use verify_cache::verify_cache;

use std::path::Path;

use rage::rpf::{Archive, EntryRef};

use crate::{Result, keys::KeySource};

fn open(path: &Path, keys: &KeySource) -> Result<Archive> {
    Ok(Archive::open(path, keys.load()?)?)
}

fn local_path(entry: EntryRef<'_>) -> &str {
    let owner = entry.owner().path();
    entry
        .entry()
        .path()
        .strip_prefix(owner)
        .unwrap_or(entry.entry().path())
        .trim_start_matches('/')
}

fn archive_path(archive: &Archive, path: &str) -> String {
    let root = archive.root().name();
    if path.is_empty() {
        return root.to_owned();
    }
    let relative = archive
        .find(path)
        .map_or_else(|| path.to_owned(), EntryRef::original_path);
    format!("{root}\\{}", relative.replace('/', "\\"))
}
