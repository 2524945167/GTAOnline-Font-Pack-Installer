//! Parse and rebuild rpf.cache using the TOCs of the final physical archives.

use std::collections::BTreeSet;

use crate::{
    crypto::joaat,
    io::le32,
    rpf::{Archive, latin1},
};

const TTSC: u32 = u32::from_le_bytes(*b"TTSC");
const TSDI: u32 = u32::from_le_bytes(*b"TSDI");
const NEDI: u32 = u32::from_le_bytes(*b"NEDI");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("rpf.cache 无效：{0}")]
    Format(&'static str),
    #[error("rpf.cache 没有与归档匹配的块：{0}")]
    Missing(String),
    #[error("rpf.cache 超出 32 位偏移范围")]
    Limit,
    #[error("rpf.cache 归档名称无效：{0}")]
    Archive(#[from] crate::rpf::Error),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Toc {
    pub hash: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chunk {
    pub root: Toc,
    pub children: Vec<Toc>,
}

pub struct Cache {
    head: [u8; 16],
    chunks: Vec<Chunk>,
}

#[derive(Debug)]
pub struct Rebuild {
    pub children: usize,
    pub added: Vec<String>,
    pub dropped: usize,
}

impl Cache {
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let head = bytes
            .get(..16)
            .ok_or(Error::Format("缺少缓存头"))?
            .try_into()
            .map_err(|_| Error::Format("缺少缓存头"))?;
        let count = read32(bytes, 16)? as usize;
        let mut start = 20usize
            .checked_add(count.checked_mul(8).ok_or(Error::Limit)?)
            .ok_or(Error::Limit)?;
        if start > bytes.len() {
            return Err(Error::Format("主索引超出文件"));
        }
        let mut chunks = Vec::new();
        for index in 0..count {
            let at = 20 + index * 8;
            let hash = read32(bytes, at)?;
            let toc = read32(bytes, at + 4)? as usize;
            let (chunk, end) = parse_chunk(bytes, start, hash, toc)?;
            chunks.push(chunk);
            start = end;
        }
        if start != bytes.len() {
            return Err(Error::Format("块结束位置与文件长度不符"));
        }
        Ok(Self { head, chunks })
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn replace_archive(&mut self, archive: &Archive) -> Result<Rebuild, Error> {
        self.replace_matching_archive(archive, None)?
            .ok_or_else(|| Error::Missing(archive.root().name().into()))
    }

    pub fn replace_archive_at(
        &mut self,
        path: &str,
        archive: &Archive,
    ) -> Result<Option<Rebuild>, Error> {
        self.replace_matching_archive(archive, Some(name_hash(path)?))
    }

    fn replace_matching_archive(
        &mut self,
        archive: &Archive,
        exact: Option<u32>,
    ) -> Result<Option<Rebuild>, Error> {
        let root = archive.root();
        let top = name_hash(&format!("update/{}", root.name().to_lowercase()))?;
        let matched = self
            .chunks
            .iter()
            .position(|c| c.root.hash == exact.unwrap_or(top));
        if exact.is_some() && matched.is_none() {
            return Ok(None);
        }
        let mut children = archive
            .direct_children()
            .map(|child| {
                let path = child.path().to_owned();
                Ok((name_hash(&path)?, path, child.header_toc()))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let keys: BTreeSet<_> = children.iter().map(|child| child.0).collect();
        let index = matched.or_else(|| {
            self.chunks.iter().position(|c| {
                c.root.bytes[..16] == root.header_toc()[..16]
                    || !c.children.is_empty()
                        && c.children.iter().all(|child| keys.contains(&child.hash))
            })
        });
        let Some(index) = index else { return Ok(None) };
        let chunk = &mut self.chunks[index];
        let known: BTreeSet<_> = chunk.children.iter().map(|child| child.hash).collect();
        let dropped = chunk
            .children
            .iter()
            .filter(|child| !keys.contains(&child.hash))
            .count();
        let added = children
            .iter()
            .filter(|child| !known.contains(&child.0))
            .map(|child| child.1.clone())
            .collect();
        children.sort_by_cached_key(|child| child.1.to_uppercase());
        chunk.root.bytes = root.header_toc().to_vec();
        chunk.children = children
            .into_iter()
            .map(|(hash, _, toc)| Toc {
                hash,
                bytes: toc.to_vec(),
            })
            .collect();
        Ok(Some(Rebuild {
            children: chunk.children.len(),
            added,
            dropped,
        }))
    }

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::from(self.head);
        bytes.extend(as_u32(self.chunks.len())?.to_le_bytes());
        bytes.resize(20 + self.chunks.len() * 8, 0);
        for (index, chunk) in self.chunks.iter().enumerate() {
            encode_chunk(&mut bytes, chunk, 20 + index * 8)?;
        }
        let check = checksum(&bytes)?;
        bytes[8..16].copy_from_slice(&check.to_le_bytes());
        Ok(bytes)
    }
}

pub fn verify_checksum(bytes: &[u8]) -> Result<bool, Error> {
    let stored = bytes.get(8..16).ok_or(Error::Format("缺少校验和"))?;
    Ok(stored == checksum(bytes)?.to_le_bytes())
}

fn name_hash(path: &str) -> Result<u32, Error> {
    Ok(joaat(&latin1(path)?))
}

fn parse_chunk(bytes: &[u8], start: usize, hash: u32, toc: usize) -> Result<(Chunk, usize), Error> {
    if read32(bytes, start)? != TTSC {
        return Err(Error::Format("缺少 TTSC"));
    }
    let index = start + 12 + read32(bytes, start + 4)? as usize;
    let end = start + 12 + read32(bytes, start + 8)? as usize;
    if toc < start + 12 || toc >= index || index >= end || end > bytes.len() {
        return Err(Error::Format("TTSC 块偏移无效"));
    }
    let count = read32(bytes, index)? as usize;
    let table_end = index + 8 + count * 8;
    if table_end + 4 > end || read32(bytes, index + 4)? != TSDI || read32(bytes, table_end)? != NEDI
    {
        return Err(Error::Format("TSDI/NEDI 索引无效"));
    }
    let root = toc_at(&bytes[..index], toc, hash)?;
    let mut children = Vec::with_capacity(count);
    for child in 0..count {
        let at = index + 8 + child * 8;
        let hash = read32(bytes, at)?;
        let offset = read32(bytes, at + 4)? as usize;
        if offset < table_end + 4 || offset >= end {
            return Err(Error::Format("子 TOC 偏移无效"));
        }
        children.push(toc_at(&bytes[..end], offset, hash)?);
    }
    Ok((Chunk { root, children }, end))
}

fn toc_at(bytes: &[u8], at: usize, hash: u32) -> Result<Toc, Error> {
    let count = read32(bytes, at + 4)? as usize;
    let names = read32(bytes, at + 8)? as usize;
    let length = 16 + count * 16 + names;
    let range = bytes
        .get(at..at + length)
        .ok_or(Error::Format("TOC 超出块范围"))?;
    Ok(Toc {
        hash,
        bytes: range.into(),
    })
}

fn encode_chunk(bytes: &mut Vec<u8>, chunk: &Chunk, index: usize) -> Result<(), Error> {
    let start = bytes.len();
    let top = (start + 12).next_multiple_of(16);
    bytes.resize(top, 0);
    put32(bytes, index, chunk.root.hash);
    put32(bytes, index + 4, as_u32(top)?);
    append_toc(bytes, &chunk.root)?;
    let table = bytes.len();
    bytes.resize(table + 12 + chunk.children.len() * 8, 0);
    put32(bytes, table, as_u32(chunk.children.len())?);
    put32(bytes, table + 4, TSDI);
    put32(bytes, table + 8 + chunk.children.len() * 8, NEDI);
    for (i, toc) in chunk.children.iter().enumerate() {
        let at = bytes.len().next_multiple_of(16);
        bytes.resize(at, 0);
        put32(bytes, table + 8 + i * 8, toc.hash);
        put32(bytes, table + 12 + i * 8, as_u32(at)?);
        append_toc(bytes, toc)?;
    }
    put32(bytes, start, TTSC);
    put32(bytes, start + 4, as_u32(table - start - 12)?);
    let length = bytes.len() - start - 12;
    put32(bytes, start + 8, as_u32(length)?);
    Ok(())
}

fn append_toc(bytes: &mut Vec<u8>, toc: &Toc) -> Result<(), Error> {
    let count = read32(&toc.bytes, 4)? as usize;
    bytes.extend(&toc.bytes);
    bytes.resize(bytes.len() + count * 2, 0);
    Ok(())
}

fn read32(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    bytes
        .get(offset..offset.saturating_add(4))
        .map(le32)
        .ok_or(Error::Format("字段越界"))
}

fn put32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn as_u32(value: usize) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::Limit)
}

fn checksum(bytes: &[u8]) -> Result<u64, Error> {
    let count = read32(bytes, 16)?;
    let seed = seed(count);
    let mut input = bytes.to_vec();
    input[8..16].copy_from_slice(&seed.to_le_bytes());
    Ok(cityhasher::hash_with_seed(input.as_slice(), seed))
}

fn seed(count: u32) -> u64 {
    let d = |value| u64::from(count.wrapping_sub(value));
    let high =
        d(3) | u64::from((count << 16).wrapping_sub(0x10000) | (count << 8).wrapping_sub(0x200));
    (((high << 16 | d(4) << 8 | d(5)) << 16) | d(6) << 8 | d(7)) << 8
}
