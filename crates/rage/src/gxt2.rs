//! GXT2 (`2TXG`) text table parser and serializer.

use std::collections::BTreeMap;

use crate::crypto::joaat;

const MAGIC: &[u8; 4] = b"2TXG";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("GXT2 文件无效：{0}")]
    Format(String),
    #[error("GXT2 字符串不能包含 NUL 字节")]
    EmbeddedNul,
    #[error("GXT2 大小超出 32 位偏移范围")]
    Limit,
}

/// Computes the lowercased JOAAT-32 key hash used by GXT2 (`joaat(key.toLowerCase())`).
#[must_use]
pub fn key_hash(key: &str) -> u32 {
    let lower: Vec<u8> = key.to_lowercase().chars().map(|ch| ch as u8).collect();
    joaat(&lower)
}

/// Parsed GXT2 text table. Preserves original bytes until modified.
#[derive(Clone, Debug)]
pub struct Gxt2 {
    raw: Option<Vec<u8>>,
    entries: BTreeMap<u32, Vec<u8>>,
}

impl Default for Gxt2 {
    fn default() -> Self {
        Self::new()
    }
}

impl Gxt2 {
    /// Creates an empty GXT2 table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            raw: None,
            entries: BTreeMap::new(),
        }
    }

    /// Parses a `2TXG` GXT2 binary table and validates all entry offsets and NUL terminators.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < 16 || &bytes[..4] != MAGIC {
            return Err(Error::Format("文件头不是 2TXG".into()));
        }
        let count = read_u32_le(bytes, 4)? as usize;
        let table_end = 8usize
            .checked_add(count.checked_mul(8).ok_or(Error::Limit)?)
            .ok_or(Error::Limit)?;
        let header_end = table_end.checked_add(8).ok_or(Error::Limit)?;
        if header_end > bytes.len() {
            return Err(Error::Format("主表长度超出文件边界".into()));
        }
        if &bytes[table_end..table_end + 4] != MAGIC {
            return Err(Error::Format("缺少第二段 2TXG 头".into()));
        }
        let end_offset = read_u32_le(bytes, table_end + 4)? as usize;
        if end_offset < header_end || end_offset > bytes.len() {
            return Err(Error::Format(format!(
                "结束偏移 {end_offset} 超出有效范围 [{header_end}, {}]",
                bytes.len()
            )));
        }

        let mut entries = BTreeMap::new();
        for i in 0..count {
            let at = 8 + i * 8;
            let hash = read_u32_le(bytes, at)?;
            let offset = read_u32_le(bytes, at + 4)? as usize;
            if offset < header_end || offset >= end_offset {
                return Err(Error::Format(format!(
                    "条目 0x{hash:08x} 字符串偏移 {offset} 越界"
                )));
            }
            let tail = &bytes[offset..end_offset];
            let Some(nul) = tail.iter().position(|&b| b == 0) else {
                return Err(Error::Format(format!(
                    "条目 0x{hash:08x} 字符串缺少 NUL 终止符"
                )));
            };
            entries.insert(hash, tail[..nul].to_vec());
        }

        Ok(Self {
            raw: Some(bytes.to_vec()),
            entries,
        })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&[u8]> {
        self.get_hash(key_hash(key))
    }

    #[must_use]
    pub fn get_str(&self, key: &str) -> Option<&str> {
        std::str::from_utf8(self.get(key)?).ok()
    }

    #[must_use]
    pub fn get_hash(&self, hash: u32) -> Option<&[u8]> {
        self.entries.get(&hash).map(Vec::as_slice)
    }

    pub fn entries(&self) -> impl Iterator<Item = (u32, &[u8])> {
        self.entries.iter().map(|(&k, v)| (k, v.as_slice()))
    }

    /// Inserts or replaces a UTF-8 string keyed by lowercased JOAAT hash.
    pub fn set(&mut self, key: &str, value: &str) -> Result<Option<Vec<u8>>, Error> {
        self.set_hash(key_hash(key), value.as_bytes())
    }

    /// Inserts or replaces raw string bytes (without trailing NUL) by hash.
    pub fn set_hash(&mut self, hash: u32, value: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        if value.contains(&0) {
            return Err(Error::EmbeddedNul);
        }
        self.raw = None;
        Ok(self.entries.insert(hash, value.to_vec()))
    }

    /// Removes an entry by key name.
    pub fn remove(&mut self, key: &str) -> Option<Vec<u8>> {
        self.remove_hash(key_hash(key))
    }

    /// Removes an entry by hash.
    pub fn remove_hash(&mut self, hash: u32) -> Option<Vec<u8>> {
        let removed = self.entries.remove(&hash);
        if removed.is_some() {
            self.raw = None;
        }
        removed
    }

    /// Serializes the GXT2 table. Unmodified tables return the original bytes verbatim.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        if let Some(raw) = &self.raw {
            return Ok(raw.clone());
        }
        let count = u32::try_from(self.entries.len()).map_err(|_| Error::Limit)?;
        let header_len = 16usize
            .checked_add(self.entries.len().checked_mul(8).ok_or(Error::Limit)?)
            .ok_or(Error::Limit)?;
        let pool_len: usize = self
            .entries
            .values()
            .try_fold(0usize, |acc, v| acc.checked_add(v.len() + 1))
            .ok_or(Error::Limit)?;
        let total_len = header_len.checked_add(pool_len).ok_or(Error::Limit)?;
        let total_u32 = u32::try_from(total_len).map_err(|_| Error::Limit)?;

        let mut out = Vec::with_capacity(total_len);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&count.to_le_bytes());

        let mut cursor = u32::try_from(header_len).map_err(|_| Error::Limit)?;
        for (&hash, value) in &self.entries {
            out.extend_from_slice(&hash.to_le_bytes());
            out.extend_from_slice(&cursor.to_le_bytes());
            let step = u32::try_from(value.len() + 1).map_err(|_| Error::Limit)?;
            cursor = cursor.checked_add(step).ok_or(Error::Limit)?;
        }

        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&total_u32.to_le_bytes());
        for value in self.entries.values() {
            out.extend_from_slice(value);
            out.push(0);
        }
        Ok(out)
    }
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Format(format!("读取 u32 越界：偏移 {offset}")))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
