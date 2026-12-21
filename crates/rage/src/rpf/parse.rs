use super::*;
use crate::io::le32;

const MAX_DEPTH: usize = 128;

impl Archive {
    pub(super) fn load_node(
        &mut self,
        base: u64,
        size: u64,
        name: &str,
        path: &str,
        depth: usize,
        descend: &impl Fn(&str) -> bool,
    ) -> Result<usize, Error> {
        if depth >= MAX_DEPTH || size < 16 {
            return Err(Error::Format(format!("{name} 的归档深度或长度无效")));
        }
        let (header_toc, encryption, mut entries) = self.read_toc(base, size, name)?;
        assign_paths(&mut entries, path)?;
        self.resolve_lengths(&mut entries, base, size, header_toc.len() as u64)?;
        let id = self.nodes.len();
        let children = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.is_archive() && descend(&entry.path))
            .map(|(i, e)| (i, e.name.clone(), e.path.clone(), e.block, e.length))
            .collect::<Vec<_>>();
        for (index, entry) in entries.iter().enumerate().skip(1) {
            if self.index.insert(entry.path.clone(), (id, index)).is_some() {
                return Err(Error::Format(format!("重复归档路径：{}", entry.path)));
            }
        }
        self.nodes.push(ArchiveNode {
            name: name.into(),
            path: path.into(),
            base,
            size,
            encryption,
            header_toc,
            entries,
            children: BTreeMap::new(),
        });
        for (index, name, path, block, length) in children {
            let child = self.load_node(
                base + u64::from(block) * BLOCK,
                length,
                &name,
                &path,
                depth + 1,
                descend,
            )?;
            self.nodes[id].children.insert(index, child);
        }
        Ok(id)
    }

    fn read_toc(
        &self,
        base: u64,
        size: u64,
        name: &str,
    ) -> Result<(Vec<u8>, Encryption, Vec<Entry>), Error> {
        let mut head = [0; 16];
        self.source.read_at(base, &mut head)?;
        let (count, names, encryption) = header(&head, size)?;
        let header_toc = self.source.bytes(base, 16 + count * 16 + names)?;
        let mut table = header_toc[16..].to_vec();
        if encryption == Encryption::Ng {
            self.keys()?.decrypt(&mut table, &latin1(name)?, size);
        }
        let entries = parse_entries(&table, count)?;
        Ok((header_toc, encryption, entries))
    }

    fn resolve_lengths(
        &self,
        entries: &mut [Entry],
        base: u64,
        size: u64,
        toc_end: u64,
    ) -> Result<(), Error> {
        let mut physical: Vec<_> = entries
            .iter_mut()
            .filter(|entry| !entry.is_dir() && entry.length > 0)
            .collect();
        physical.sort_unstable_by_key(|entry| entry.block);
        let mut end = size;
        for entry in physical.into_iter().rev() {
            let at = u64::from(entry.block) * BLOCK;
            if at < toc_end || at >= size || at >= end {
                return Err(Error::Format(format!("{} 的块偏移越界或重叠", entry.path)));
            }
            if matches!(entry.kind, EntryKind::Resource { packed: ESCAPE, .. }) {
                let mut head = [0; 16];
                self.source.read_at(base + at, &mut head)?;
                let true_len = u64::from(u32::from_le_bytes([head[7], head[14], head[5], head[2]]));
                let span = end - at;
                // Legacy inputs may use a block span instead of recording a length in the resource header.
                entry.length = if (u64::from(ESCAPE)..=span).contains(&true_len) {
                    true_len
                } else {
                    span
                };
                if entry.length < u64::from(ESCAPE) {
                    return Err(Error::Format(format!("{} 的大资源长度无效", entry.path)));
                }
            }
            if entry.length > end - at {
                return Err(Error::Format(format!("{} 的载荷超出块范围", entry.path)));
            }
            end = at;
        }
        Ok(())
    }
}

fn header(bytes: &[u8; 16], size: u64) -> Result<(usize, usize, Encryption), Error> {
    let count = le32(&bytes[4..]) as usize;
    let names = le32(&bytes[8..]) as usize;
    let toc_len = 16u64 + count as u64 * 16 + names as u64;
    if le32(bytes) != MAGIC
        || count == 0
        || names == 0
        || toc_len > size
        || toc_len > usize::MAX as u64
    {
        return Err(Error::Format("签名或 TOC 范围无效".into()));
    }
    let encryption = match le32(&bytes[12..]) {
        0 => Encryption::None,
        0x4e45_504f => Encryption::Open,
        0x0fef_ffff => Encryption::Ng,
        other => return Err(Error::Encryption(other)),
    };
    Ok((count, names, encryption))
}

fn parse_entries(table: &[u8], count: usize) -> Result<Vec<Entry>, Error> {
    let (records, names) = table.split_at(count * 16);
    records
        .as_chunks::<16>()
        .0
        .iter()
        .map(|record| {
            let name_offset = usize::from(u16::from_le_bytes([record[0], record[1]]));
            let name = names
                .get(name_offset..)
                .and_then(|name| {
                    name.iter()
                        .position(|&byte| byte == 0)
                        .map(|end| &name[..end])
                })
                .ok_or_else(|| Error::Format(format!("无效名称偏移：{name_offset}")))?;
            let name: String = name.iter().copied().map(char::from).collect();
            let size = le32(&record[2..]) & ESCAPE;
            let block = le32(&record[5..]) & ESCAPE;
            let a = le32(&record[8..]);
            let b = le32(&record[12..]);
            let kind = if le32(&record[4..]) == DIR {
                EntryKind::Directory { first: a, count: b }
            } else if block & 0x80_0000 != 0 {
                EntryKind::Resource {
                    packed: size,
                    system: a,
                    graphics: b,
                }
            } else {
                EntryKind::Binary {
                    packed: size,
                    size: a,
                    encrypted: b,
                }
            };
            let length = match kind {
                EntryKind::Directory { .. } => 0,
                EntryKind::Resource { .. } => u64::from(size),
                EntryKind::Binary {
                    packed: 0, size, ..
                } => u64::from(size),
                EntryKind::Binary { packed, .. } => u64::from(packed),
            };
            Ok(Entry {
                name,
                path: String::new(),
                local: String::new(),
                block: block & 0x7f_ffff,
                length,
                kind,
            })
        })
        .collect()
}

fn assign_paths(entries: &mut [Entry], prefix: &str) -> Result<(), Error> {
    if !entries[0].is_dir() {
        return Err(Error::Format("TOC 根条目不是目录".into()));
    }
    let mut seen = vec![false; entries.len()];
    seen[0] = true;
    let mut pending = vec![0usize];
    while let Some(directory) = pending.pop() {
        let EntryKind::Directory { first, count } = entries[directory].kind else {
            continue;
        };
        let first = first as usize;
        let end = first
            .checked_add(count as usize)
            .filter(|&end| end <= entries.len())
            .ok_or_else(|| Error::Format("目录条目范围越界".into()))?;
        let parent = entries[directory].local.clone();
        for index in first..end {
            let entry = &mut entries[index];
            if seen[index] || entry.name.is_empty() || entry.name.contains(['/', '\\']) {
                return Err(Error::Format(format!(
                    "目录循环、重复引用或无效名称：{}",
                    entry.name
                )));
            }
            let name = normalize_path(&entry.name)?;
            entry.local = join(&parent, &name);
            entry.path = join(prefix, &entry.local);
            seen[index] = true;
            if entry.is_dir() {
                pending.push(index);
            }
        }
    }
    if seen.contains(&false) {
        return Err(Error::Format("TOC 含无法从根目录访问的条目".into()));
    }
    Ok(())
}

pub(super) fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(first: u32, count: u32) -> Entry {
        Entry {
            name: "name".into(),
            path: String::new(),
            local: String::new(),
            block: 0,
            length: 0,
            kind: EntryKind::Directory { first, count },
        }
    }

    #[test]
    fn rejects_cycles_overruns_and_unreachable_entries() {
        assert!(assign_paths(&mut [directory(0, 1)], "").is_err());
        assert!(assign_paths(&mut [directory(1, 1)], "").is_err());
        assert!(assign_paths(&mut [directory(1, 0), directory(2, 0)], "").is_err());
        assert!(assign_paths(&mut [directory(1, 1), directory(0, 1)], "").is_err());
        assert!(assign_paths(&mut [directory(1, 1), directory(2, 0)], "").is_ok());
    }

    #[test]
    fn rejects_bad_name_and_header() {
        let mut table = [0; 17];
        table[0] = 1;
        assert!(parse_entries(&table, 1).is_err());
        table[0] = 0;
        table[16] = 1;
        assert!(parse_entries(&table, 1).is_err());
        let mut head = [0; 16];
        head[..4].copy_from_slice(&MAGIC.to_le_bytes());
        head[4] = 1;
        head[8] = 1;
        assert!(header(&head, 32).is_err());
        assert!(header(&head, 33).is_ok());
        head[12..].copy_from_slice(&0x0fff_fff9u32.to_le_bytes());
        assert!(matches!(
            header(&head, 33),
            Err(Error::Encryption(0x0fff_fff9))
        ));
    }

    #[test]
    fn filters_nested_archives_without_reading_their_headers() {
        let names = b"\0unreadable.rpf\0";
        let mut raw = vec![0; 1024];
        raw[..16].copy_from_slice(
            &[MAGIC, 2, names.len() as u32, 0]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        raw[20..24].copy_from_slice(&DIR.to_le_bytes());
        raw[24..28].copy_from_slice(&1u32.to_le_bytes());
        raw[28..32].copy_from_slice(&1u32.to_le_bytes());
        raw[32] = 1;
        raw[37] = 1;
        raw[40..44].copy_from_slice(&512u32.to_le_bytes());
        raw[48..48 + names.len()].copy_from_slice(names);
        let raw: Arc<[u8]> = raw.into();
        let filtered = Archive::load(
            Source::Bytes(raw.clone()),
            1024,
            "root.rpf",
            None,
            &|path| path != "unreadable.rpf",
        );
        assert!(filtered.is_ok_and(|archive| {
            archive
                .find("unreadable.rpf")
                .is_some_and(|entry| entry.nested().is_none())
        }));
        assert!(Archive::from_bytes(raw, "root.rpf", None).is_err());
    }
}
