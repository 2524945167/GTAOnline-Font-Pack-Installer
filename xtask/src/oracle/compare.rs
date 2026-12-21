use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
    sync::Arc,
};

use rage::{
    cache::{self, Cache},
    crypto::NgKeys,
    rpf::{Archive, EntryKind, EntryRef},
};

use super::{Archives, Config, EntryDifference, LogicalComparator};

#[derive(Debug, thiserror::Error)]
pub enum CompareError {
    #[error(transparent)]
    Crypto(#[from] rage::crypto::Error),
    #[error(transparent)]
    Archive(#[from] rage::rpf::Error),
    #[error(transparent)]
    Cache(#[from] rage::cache::Error),
    #[error("{path}：{source}")]
    Io { path: String, source: io::Error },
    #[error("{0} 的 rpf.cache 校验和不符")]
    Checksum(String),
    #[error("{side} 的 rpf.cache 与 {archive} 的 TOC 不符")]
    CacheToc { side: &'static str, archive: String },
    #[error("读取 {archive} 的 {entry} 失败：{source}")]
    Content {
        archive: String,
        entry: String,
        source: rage::rpf::Error,
    },
}

#[derive(Default)]
pub struct ArchiveComparison {
    pub equal: usize,
    pub only_left: usize,
    pub only_right: usize,
    pub different: usize,
    pub storage_only: usize,
    pub differences: Vec<EntryDifference>,
}

pub struct RpfComparator {
    keys: Arc<NgKeys>,
}

impl RpfComparator {
    pub fn new(keys: Arc<NgKeys>) -> Self {
        Self { keys }
    }

    pub fn from_config(config: &Config) -> Result<Self, CompareError> {
        let keys = if config.container.is_file() {
            NgKeys::from_container(&config.container)?
        } else {
            NgKeys::from_environment()?
        };
        Ok(Self::new(Arc::new(keys)))
    }

    pub fn compare_paths(
        &self,
        left: &Path,
        right: &Path,
    ) -> Result<ArchiveComparison, CompareError> {
        let left = Archive::open(left, Arc::clone(&self.keys))?;
        let right = Archive::open(right, Arc::clone(&self.keys))?;
        compare_archives(&left, &right)
    }
}

pub fn compare_archives(
    left: &Archive,
    right: &Archive,
) -> Result<ArchiveComparison, CompareError> {
    let mut report = ArchiveComparison::default();
    let a = file_entries(left);
    let b = file_entries(right);
    let paths: BTreeSet<_> = a.keys().chain(b.keys()).copied().collect();
    for path in paths {
        let reason = match (a.get(path), b.get(path)) {
            (Some(&lhs), Some(&rhs)) if lhs.nested().is_some() && rhs.nested().is_some() => None,
            (Some(&lhs), Some(&rhs)) => compare_entry(&mut report, lhs, rhs)?,
            (Some(_), None) => {
                report.only_left += 1;
                Some("仅左侧存在")
            }
            (None, Some(_)) => {
                report.only_right += 1;
                Some("仅右侧存在")
            }
            (None, None) => None,
        };
        if let Some(reason) = reason {
            report
                .differences
                .push(difference(left.root().name(), path, reason));
        }
    }
    Ok(report)
}

fn file_entries(archive: &Archive) -> BTreeMap<&str, EntryRef<'_>> {
    archive
        .entries()
        .filter(|entry| !matches!(entry.entry().kind(), EntryKind::Directory { .. }))
        .map(|entry| (entry.entry().path(), entry))
        .collect()
}

fn compare_entry(
    report: &mut ArchiveComparison,
    left: EntryRef<'_>,
    right: EntryRef<'_>,
) -> Result<Option<&'static str>, CompareError> {
    use rage::rpf::EntryComparison::*;
    let comparison = rage::rpf::compare_entries(left, right, |a, b| {
        left.entry().path() == "fontpack-installer.json"
            && left.owner().path().is_empty()
            && right.owner().path().is_empty()
            && left.owner().name() == "update.rpf"
            && same_marker(a, b)
    })
    .map_err(|source| CompareError::Content {
        archive: left.owner().name().into(),
        entry: left.entry().path().into(),
        source,
    })?;
    match comparison {
        Equal => report.equal += 1,
        StorageOnly => report.storage_only += 1,
        Kind | Content => report.different += 1,
    }
    Ok(match comparison {
        Kind => Some("条目类型或资源标志不同"),
        Content => Some("解密解压后的内容不同"),
        Equal | StorageOnly => None,
    })
}

fn same_marker(a: &[u8], b: &[u8]) -> bool {
    fn marker(bytes: &[u8]) -> Option<serde_json::Value> {
        let mut value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let object = value.as_object_mut()?;
        object.get("installer")?.as_str()?;
        if !object.shift_remove("time")?.is_string() {
            return None;
        }
        Some(value)
    }
    marker(a).zip(marker(b)).is_some_and(|(a, b)| a == b)
}

impl LogicalComparator for RpfComparator {
    type Error = CompareError;

    fn compare(
        &self,
        expected: &Archives,
        actual: &Archives,
    ) -> Result<Vec<EntryDifference>, Self::Error> {
        let mut differences = Vec::new();
        let (left_cache, right_cache) = (read_cache(&expected.cache)?, read_cache(&actual.cache)?);
        for (name, left, right, generated) in [
            ("update.rpf", &expected.update, &actual.update, (true, true)),
            (
                "update2.rpf",
                &expected.update2,
                &actual.update2,
                (expected.update2_generated, actual.update2_generated),
            ),
        ] {
            let a = Archive::open_named(left, name, Arc::clone(&self.keys))?;
            let b = Archive::open_named(right, name, Arc::clone(&self.keys))?;
            for (archive, cache, changed, side) in [
                (&a, &left_cache, generated.0, "左侧"),
                (&b, &right_cache, generated.1, "右侧"),
            ] {
                if changed && !cache_has_tocs(cache, archive) {
                    return Err(CompareError::CacheToc {
                        side,
                        archive: name.into(),
                    });
                }
            }
            differences.extend(compare_archives(&a, &b)?.differences);
        }
        let left = cache_index(&left_cache);
        let right = cache_index(&right_cache);
        for key in left
            .keys()
            .chain(right.keys())
            .copied()
            .collect::<BTreeSet<_>>()
        {
            if left.get(&key) != right.get(&key) {
                differences.push(difference(
                    "rpf.cache",
                    &format!("{key:08x}"),
                    "索引块或直接子项集合不同",
                ));
            }
        }
        Ok(differences)
    }
}

fn read_cache(path: &Path) -> Result<Cache, CompareError> {
    let bytes = fs::read(path).map_err(|source| CompareError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if !cache::verify_checksum(&bytes)? {
        return Err(CompareError::Checksum(path.display().to_string()));
    }
    Ok(Cache::parse(&bytes)?)
}

fn cache_has_tocs(cache: &Cache, archive: &Archive) -> bool {
    let root = archive.root();
    let hash = rage::crypto::joaat(format!("update/{}", root.name()).as_bytes());
    let Some(chunk) = cache.chunks().iter().find(|chunk| chunk.root.hash == hash) else {
        return false;
    };
    let expected: BTreeMap<_, _> = archive
        .direct_children()
        .map(|child| {
            (
                rage::crypto::joaat(&rage::text::encode_latin1(child.path())),
                child.header_toc(),
            )
        })
        .collect();
    chunk.root.bytes == root.header_toc()
        && chunk.children.len() == expected.len()
        && chunk.children.iter().all(|child| {
            expected
                .get(&child.hash)
                .is_some_and(|toc| *toc == child.bytes)
        })
}

fn cache_index(cache: &Cache) -> BTreeMap<u32, Vec<u32>> {
    cache
        .chunks()
        .iter()
        .map(|chunk| {
            let mut children: Vec<_> = chunk.children.iter().map(|toc| toc.hash).collect();
            children.sort_unstable();
            (chunk.root.hash, children)
        })
        .collect()
}

fn difference(archive: &str, path: &str, reason: &str) -> EntryDifference {
    EntryDifference {
        archive: archive.into(),
        entry: path.into(),
        detail: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::same_marker;

    #[test]
    fn only_timestamp_may_change_in_marker() {
        let baseline = br#"{"installer":"1.9.1","time":"a","kits":[{"id":"sample","version":1}],"params":{"p":10}}"#;
        let newer = br#"{"time":"b","installer":"1.9.1","params":{"p":10},"kits":[{"version":1,"id":"sample"}]}"#;
        assert!(same_marker(baseline, newer));
        for changed in [
            br#"{"installer":"1.9.2","time":"b","kits":[{"id":"sample","version":1}],"params":{"p":10}}"#.as_slice(),
            br#"{"installer":"1.9.1","time":"b","kits":[{"id":"sample","version":2}],"params":{"p":10}}"#,
            br#"{"installer":"1.9.1","time":"b","kits":[{"id":"sample","version":1}],"params":{"p":11}}"#,
            br#"{"installer":"1.9.1","kits":[{"id":"sample","version":1}],"params":{"p":10}}"#,
        ] {
            assert!(!same_marker(baseline, changed));
        }
    }
}
