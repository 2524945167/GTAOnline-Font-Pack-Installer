use std::path::Path;

use rage::rpf::EntryKind;

use crate::{Result, keys::KeySource};

pub fn check(keys: &KeySource, path: &Path) -> Result<Vec<String>> {
    let archive = match super::open(path, keys) {
        Ok(archive) => archive,
        Err(crate::Error::Rpf(rage::rpf::Error::Format(message))) => return Ok(vec![message]),
        Err(err) => return Err(err),
    };
    let mut problems = Vec::new();
    for item in archive.entries() {
        if matches!(item.entry().kind(), EntryKind::Directory { .. }) || item.nested().is_some() {
            continue;
        }
        if let Err(err) = item.check_payload() {
            problems.push(format!("{}：{err}", item.entry().path()));
        }
    }
    Ok(problems)
}
