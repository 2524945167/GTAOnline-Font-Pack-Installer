use std::{fs, path::Path};

use crate::{Result, keys::KeySource};

pub fn verify_cache(keys: &KeySource, path: &Path, cache: &Path, vanilla: &Path) -> Result<String> {
    let archive = super::open(path, keys)?;
    let (cache, vanilla) = (fs::read(cache)?, fs::read(vanilla)?);
    let missing = archive
        .archives()
        .filter(|node| memchr::memmem::find(&cache, node.header_toc()).is_none())
        .map(|node| super::archive_path(&archive, node.path()))
        .collect::<Vec<_>>();
    let mut count = 0;
    let (mut lo, mut hi) = (-1, -1);
    for (i, value) in cache.iter().enumerate() {
        if Some(value) != vanilla.get(i) {
            if count == 0 {
                lo = i as i64;
            }
            hi = i as i64;
            count += 1;
        }
    }
    Ok(format!(
        "cache contains all {} TOCs of new update.rpf: {} {}; size {}=={}; bytes changed vs vanilla: {count} in [{lo}, {hi}]",
        archive.archives().count(),
        missing.is_empty(),
        missing.join(","),
        cache.len(),
        vanilla.len()
    ))
}
