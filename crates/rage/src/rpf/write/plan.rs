mod storage;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::Arc,
};

use rayon::prelude::*;
use sha2::{Digest, Sha256};

use super::{BlobCache, Change, ChangeSet, EntryIdentity, EntryLayout, Layout, WriteOptions, tree};
use crate::rpf::{
    Archive, ArchiveNode, BLOCK, DIR, Encryption, EntryKind, Error, MAGIC, Source, StoredEntry,
    latin1, parse::join,
};

struct Routes<'a> {
    files: Vec<BTreeMap<String, &'a Change>>,
    last: Vec<BTreeSet<String>>,
}

pub(super) struct Plan<'a> {
    pub(super) head: Vec<u8>,
    pub(super) plain_toc: Vec<u8>,
    pub(super) parts: Vec<Part<'a>>,
    pub(super) size: u64,
    pub(super) has_last: bool,
}

pub(super) struct Part<'a> {
    pub(super) index: usize,
    pub(super) path: String,
    pub(super) at: u64,
    pub(super) kind: EntryKind,
    pub(super) data: Data<'a>,
}

pub(super) enum Data<'a> {
    Original { offset: u64, length: u64 },
    Bytes(Vec<u8>),
    Archive(&'a Arc<[u8]>),
    Stored(&'a StoredEntry),
    Nested(Box<Plan<'a>>),
}

pub(super) fn build<'a>(
    archive: &Archive,
    changes: &'a ChangeSet,
    options: WriteOptions,
    cache: Option<&dyn BlobCache>,
) -> Result<Plan<'a>, Error> {
    let mut routes = Routes {
        files: (0..archive.nodes.len()).map(|_| BTreeMap::new()).collect(),
        last: (0..archive.nodes.len()).map(|_| BTreeSet::new()).collect(),
    };
    let mut paths = BTreeMap::new();
    for (path, change) in &changes.files {
        let path = archive.normalize(path)?;
        if paths.insert(path.clone(), change).is_some() {
            return Err(Error::Format(format!("同一路径存在重复变更：{path}")));
        }
        let (node, local) = tree::route(archive, &path);
        routes.files[node].insert(local, change);
    }
    for path in &changes.last {
        let path = archive.normalize(path)?;
        let (node, local) = tree::route(archive, &path);
        routes.last[node].insert(local);
    }
    for path in paths.keys().chain(changes.last.iter()) {
        let path = archive.normalize(path)?;
        if path
            .match_indices('/')
            .any(|(index, _)| paths.contains_key(&path[..index]))
        {
            return Err(Error::Format(format!("变更与整条目替换重叠：{path}")));
        }
    }
    build_node(archive, 0, &routes, options.toc_reserve, cache)?
        .ok_or_else(|| Error::Format("缺少根归档".into()))
}

fn build_node<'a>(
    archive: &Archive,
    id: usize,
    routes: &Routes<'a>,
    reserve: u32,
    cache: Option<&dyn BlobCache>,
) -> Result<Option<Plan<'a>>, Error> {
    let node = &archive.nodes[id];
    let mut nested = BTreeMap::new();
    for (&index, &child) in &node.children {
        let path = &node.entries[index].local;
        if !routes.files[id].contains_key(path)
            && let Some(plan) = build_node(archive, child, routes, 0, cache)?
        {
            nested.insert(index, plan);
        }
    }
    if id != 0
        && nested.is_empty()
        && routes.files[id].is_empty()
        && routes.last[id].is_empty()
        && node.encryption == Encryption::Ng
    {
        return Ok(None);
    }
    let order = tree::order(node, &routes.files[id], &routes.last[id])?;
    assemble(archive, node, order, &mut nested, reserve, cache).map(Some)
}

fn assemble<'a>(
    archive: &Archive,
    node: &ArchiveNode,
    order: Vec<tree::Item<'a>>,
    nested: &mut BTreeMap<usize, Plan<'a>>,
    reserve: u32,
    cache: Option<&dyn BlobCache>,
) -> Result<Plan<'a>, Error> {
    let count = order.len();
    let (names, offsets) = name_table(&order)?;
    let mut toc = vec![0; count * 16];
    let mut parts = Vec::new();
    let mut end =
        (16 + toc.len() as u64 + names.len() as u64 + u64::from(reserve)).next_multiple_of(BLOCK);
    let packed: Vec<_> = order
        .par_iter()
        .map(|item| {
            item.change
                .map(|change| storage::store_change(archive, node, item, change, cache))
                .transpose()
        })
        .collect::<Result<_, Error>>()?;
    write_directories(&mut toc, &order, &offsets);
    let mut files: Vec<_> = order
        .into_iter()
        .zip(packed)
        .enumerate()
        .filter(|(_, (item, _))| item.children.is_none())
        .collect();
    files.sort_by_key(|(_, (item, _))| item.last);
    let has_last = files.iter().any(|(_, (item, _))| item.last);
    for (index, (item, packed)) in files {
        let (kind, data) = payload(node, &item, packed, nested)?;
        let path = join(&node.path, &item.local);
        let block = encode_entry(&mut toc[index * 16..][..16], offsets[index], end, kind)
            .ok_or_else(|| Error::Limit(format!("{path} 的起始块超出 4 GiB 边界")))?;
        let length = data.len();
        parts.push(Part {
            index,
            path,
            at: u64::from(block) * BLOCK,
            kind,
            data,
        });
        end = (end + length).next_multiple_of(BLOCK);
    }
    toc.extend(&names);
    let plain_toc = toc.clone();
    archive
        .keys()?
        .encrypt(&mut toc, &latin1(&node.name)?, end)?;
    let head = frame_toc(count, names.len(), toc);
    Ok(Plan {
        head,
        plain_toc,
        parts,
        size: end,
        has_last,
    })
}

fn write_directories(toc: &mut [u8], order: &[tree::Item<'_>], offsets: &[u16]) {
    for (index, item) in order.iter().enumerate() {
        if let Some((first, count)) = item.children {
            let record = &mut toc[index * 16..][..16];
            record[..2].copy_from_slice(&offsets[index].to_le_bytes());
            record[4..8].copy_from_slice(&DIR.to_le_bytes());
            record[8..12].copy_from_slice(&first.to_le_bytes());
            record[12..16].copy_from_slice(&count.to_le_bytes());
        }
    }
}

fn frame_toc(count: usize, names: usize, toc: Vec<u8>) -> Vec<u8> {
    let mut head = Vec::with_capacity(16 + toc.len());
    for field in [MAGIC, count as u32, names as u32, Encryption::Ng as u32] {
        head.extend(field.to_le_bytes());
    }
    head.extend(toc);
    head
}

fn name_table(order: &[tree::Item<'_>]) -> Result<(Vec<u8>, Vec<u16>), Error> {
    let mut known = BTreeMap::new();
    let mut names = Vec::new();
    let mut offsets = Vec::with_capacity(order.len());
    for item in order {
        let offset = match known.entry(&item.name) {
            std::collections::btree_map::Entry::Occupied(value) => *value.get(),
            std::collections::btree_map::Entry::Vacant(slot) => {
                let offset = u16::try_from(names.len())
                    .map_err(|_| Error::Limit("名称表超过 64 KiB".into()))?;
                names.extend(latin1(&item.name)?);
                names.push(0);
                slot.insert(offset);
                offset
            }
        };
        offsets.push(offset);
    }
    if names.len() > 65536 {
        return Err(Error::Limit("名称表超过 64 KiB".into()));
    }
    names.resize(names.len().next_multiple_of(16), 0);
    Ok((names, offsets))
}

fn encode_entry(record: &mut [u8], name: u16, offset: u64, kind: EntryKind) -> Option<u32> {
    let block = offset / BLOCK;
    if block >= 1 << 23 {
        return None;
    }
    let (size, block_bits, a, b) = match kind {
        EntryKind::Binary {
            packed,
            size,
            encrypted,
        } => (packed, block, size, encrypted),
        EntryKind::Resource {
            packed,
            system,
            graphics,
        } => (packed, block | 0x80_0000, system, graphics),
        EntryKind::Directory { .. } => return None,
    };
    let first = u64::from(name) | (u64::from(size) << 16) | (block_bits << 40);
    record[..8].copy_from_slice(&first.to_le_bytes());
    record[8..12].copy_from_slice(&a.to_le_bytes());
    record[12..16].copy_from_slice(&b.to_le_bytes());
    Some(block as u32)
}

fn payload<'a>(
    node: &ArchiveNode,
    item: &tree::Item<'_>,
    packed: Option<(EntryKind, Data<'a>)>,
    nested: &mut BTreeMap<usize, Plan<'a>>,
) -> Result<(EntryKind, Data<'a>), Error> {
    if let Some(output) = packed {
        return Ok(output);
    }
    let index = item.old.ok_or_else(|| Error::Missing(item.local.clone()))?;
    if let Some(plan) = nested.remove(&index) {
        let size = u32::try_from(plan.size).map_err(|_| Error::Limit(item.local.clone()))?;
        return Ok((
            EntryKind::Binary {
                packed: 0,
                size,
                encrypted: 0,
            },
            Data::Nested(Box::new(plan)),
        ));
    }
    let entry = &node.entries[index];
    Ok((
        entry.kind,
        Data::Original {
            offset: node.base + u64::from(entry.block) * BLOCK,
            length: entry.length,
        },
    ))
}

impl Data<'_> {
    pub(super) fn len(&self) -> u64 {
        match self {
            Self::Original { length, .. } => *length,
            Self::Bytes(bytes) => bytes.len() as u64,
            Self::Archive(bytes) => bytes.len() as u64,
            Self::Stored(entry) => entry.length,
            Self::Nested(plan) => plan.size,
        }
    }

    pub(super) fn identity(&self) -> EntryIdentity {
        match self {
            Self::Original { offset, .. } => EntryIdentity::Original { offset: *offset },
            Self::Bytes(bytes) => EntryIdentity::Rebuilt(Sha256::digest(bytes).into()),
            Self::Archive(bytes) => EntryIdentity::Rebuilt(Sha256::digest(bytes).into()),
            Self::Stored(entry) => EntryIdentity::Rebuilt(entry.digest),
            Self::Nested(plan) => EntryIdentity::Rebuilt(plan.digest()),
        }
    }

    pub(super) fn write(
        &self,
        source: &Source,
        sink: &mut impl Write,
        scratch: &mut [u8],
    ) -> Result<(), Error> {
        match self {
            Self::Bytes(bytes) => sink.write_all(bytes)?,
            Self::Archive(bytes) => sink.write_all(bytes)?,
            Self::Stored(entry) => entry.write(sink, scratch)?,
            Self::Nested(plan) => plan.write(source, sink, scratch)?,
            Self::Original { offset, length } => {
                let mut copied = 0;
                while copied < *length {
                    let count = (*length - copied).min(scratch.len() as u64) as usize;
                    source.read_at(offset + copied, &mut scratch[..count])?;
                    sink.write_all(&scratch[..count])?;
                    copied += count as u64;
                }
            }
        }
        Ok(())
    }
}

impl Plan<'_> {
    pub(super) fn write(
        &self,
        source: &Source,
        sink: &mut impl Write,
        scratch: &mut [u8],
    ) -> Result<(), Error> {
        sink.write_all(&self.head)?;
        let mut end = self.head.len() as u64;
        for part in &self.parts {
            pad(sink, part.at - end)?;
            part.data.write(source, sink, scratch)?;
            end = part.at + part.data.len();
        }
        pad(sink, self.size - end)
    }

    fn digest(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(&self.head);
        for part in &self.parts {
            hash.update(part.data.len().to_le_bytes());
            match part.data.identity() {
                EntryIdentity::Original { offset } => hash.update(offset.to_le_bytes()),
                EntryIdentity::Rebuilt(digest) => hash.update(digest),
            }
        }
        hash.finalize().into()
    }

    pub(super) fn layout(&self) -> Layout {
        let mut layout = Layout {
            size: self.size,
            entries: Vec::new(),
        };
        self.append_layout(0, &mut layout.entries);
        layout
    }

    fn append_layout(&self, base: u64, entries: &mut Vec<EntryLayout>) {
        for part in &self.parts {
            entries.push(EntryLayout {
                path: part.path.clone(),
                offset: base + part.at,
                length: part.data.len(),
                kind: part.kind,
                identity: part.data.identity(),
            });
            if let Data::Nested(plan) = &part.data {
                plan.append_layout(base + part.at, entries);
            }
        }
    }
}

fn pad(sink: &mut impl Write, mut bytes: u64) -> Result<(), Error> {
    let zero = [0; 8192];
    while bytes != 0 {
        let size = bytes.min(zero.len() as u64) as usize;
        sink.write_all(&zero[..size])?;
        bytes -= size as u64;
    }
    Ok(())
}
