use std::{collections::BTreeSet, path::Path};

use rage::rpf::{EntryKind, compare_entries};

use crate::{Result, keys::KeySource};

pub fn diff(keys: &KeySource, left: &Path, right: &Path) -> Result<Vec<String>> {
    let keys = keys.load()?;
    let left = rage::rpf::Archive::open(left, keys.clone())?;
    let right = rage::rpf::Archive::open(right, keys)?;
    let paths: BTreeSet<_> = left
        .entries()
        .chain(right.entries())
        .filter(|entry| !matches!(entry.entry().kind(), EntryKind::Directory { .. }))
        .map(|entry| entry.entry().path())
        .collect();
    let mut differences = Vec::new();
    for path in paths {
        let find = |archive: &rage::rpf::Archive| {
            archive
                .find(path)
                .is_some_and(|entry| !matches!(entry.entry().kind(), EntryKind::Directory { .. }))
        };
        match (find(&left), find(&right)) {
            (false, true) => differences.push(format!("新增 {path}")),
            (true, false) => differences.push(format!("删除 {path}")),
            _ => {
                if let (Some(a), Some(b)) = (left.find(path), right.find(path))
                    && !compare_entries(a, b, |_, _| false)?.is_equal()
                {
                    differences.push(format!("不同 {path}"));
                }
            }
        }
    }
    Ok(differences)
}
