//! PSO block and array-rebuilding support (PSIN/PMAP rebuild with verbatim PSCH).

use super::{
    Error, Section,
    parse::{parse_pmap, parse_sections},
};

/// Maximum single PSO data block size encodable by the 20-bit pointer offset field.
pub const MAX_BLOCK_SIZE: usize = 1 << 20;

/// Decodes a 32-bit PSO pointer into `(1-based block_id, byte_offset)`.
#[must_use]
pub fn decode_ptr(ptr: u32) -> Option<(u32, usize)> {
    let block_id = ptr & 0xfff;
    if block_id == 0 {
        return None;
    }
    Some((block_id, (ptr >> 12) as usize))
}

/// Encodes `(1-based block_id, byte_offset)` into a 32-bit PSO pointer.
pub fn encode_ptr(block_id: u32, offset: usize) -> Result<u32, Error> {
    if block_id == 0 || block_id > 0xfff || offset >= MAX_BLOCK_SIZE {
        return Err(Error::OutOfBounds(format!(
            "PSO 指针编码越界：块 {block_id}，偏移 {offset}"
        )));
    }
    Ok(((offset as u32) << 12) | block_id)
}

/// Mutable representation of a single `PSIN` data block tracked by `PMAP`.
#[derive(Clone, Debug)]
pub struct EditableBlock {
    pub id: u32,
    pub pmap_at: usize,
    pub name_hash: u32,
    pub orig_offset: u32,
    pub orig_len: u32,
    pub data: Vec<u8>,
}

/// Editable PSO document supporting block growth, replacement, pointer allocation, and rebuild.
#[derive(Clone, Debug)]
pub struct PsoBuilder {
    psin_section: Section,
    orig_psin: Vec<u8>,
    pmap: Vec<u8>,
    psch: Vec<u8>,
    root_block: u32,
    blocks: Vec<EditableBlock>,
}

impl PsoBuilder {
    /// Parses a PSO buffer (`PSIN`, `PMAP`, `PSCH`) into editable blocks while preserving `PSCH`.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let sections = parse_sections(bytes)?;
        let psin = *sections.get(b"PSIN").ok_or(Error::MissingSection("PSIN"))?;
        let pmap = *sections.get(b"PMAP").ok_or(Error::MissingSection("PMAP"))?;
        let psch = *sections.get(b"PSCH").ok_or(Error::MissingSection("PSCH"))?;
        if psin.len < 16 {
            return Err(Error::Format("PSIN 节长度不足 16 字节".into()));
        }
        let (root_block, parsed) = parse_pmap(bytes, pmap, psin)?;
        let orig_psin = bytes[psin.offset..psin.offset + psin.len].to_vec();
        let blocks = parsed
            .into_iter()
            .enumerate()
            .map(|(i, b)| {
                let start = b.offset as usize;
                let end = start + b.len as usize;
                EditableBlock {
                    id: b.id,
                    pmap_at: 16 + i * 16,
                    name_hash: b.name_hash,
                    orig_offset: b.offset,
                    orig_len: b.len,
                    data: orig_psin[start..end].to_vec(),
                }
            })
            .collect();
        Ok(Self {
            psin_section: psin,
            orig_psin,
            pmap: bytes[pmap.offset..pmap.offset + pmap.len].to_vec(),
            psch: bytes[psch.offset..psch.offset + psch.len].to_vec(),
            root_block,
            blocks,
        })
    }

    #[must_use]
    pub fn psin_section(&self) -> Section {
        self.psin_section
    }

    #[must_use]
    pub fn root_block(&self) -> u32 {
        self.root_block
    }

    #[must_use]
    pub fn blocks(&self) -> &[EditableBlock] {
        &self.blocks
    }

    pub fn block(&self, id: u32) -> Result<&EditableBlock, Error> {
        let idx = id
            .checked_sub(1)
            .and_then(|i| usize::try_from(i).ok())
            .ok_or_else(|| Error::OutOfBounds(format!("无效 PSO 块编号：{id}")))?;
        self.blocks
            .get(idx)
            .ok_or_else(|| Error::OutOfBounds(format!("PSO 块编号越界：{id}")))
    }

    pub fn block_mut(&mut self, id: u32) -> Result<&mut EditableBlock, Error> {
        let idx = id
            .checked_sub(1)
            .and_then(|i| usize::try_from(i).ok())
            .ok_or_else(|| Error::OutOfBounds(format!("无效 PSO 块编号：{id}")))?;
        self.blocks
            .get_mut(idx)
            .ok_or_else(|| Error::OutOfBounds(format!("PSO 块编号越界：{id}")))
    }

    #[must_use]
    pub fn find_block_ids(&self, name_hash: u32) -> Vec<u32> {
        self.blocks
            .iter()
            .filter(|b| b.name_hash == name_hash)
            .map(|b| b.id)
            .collect()
    }

    #[must_use]
    pub fn find_block_id(&self, name_hash: u32) -> Option<u32> {
        self.blocks
            .iter()
            .find(|b| b.name_hash == name_hash)
            .map(|b| b.id)
    }

    /// Returns a slice starting at the PSO pointer `ptr` with `len` bytes.
    pub fn slice_at(&self, ptr: u32, len: usize) -> Result<&[u8], Error> {
        let (id, off) =
            decode_ptr(ptr).ok_or_else(|| Error::OutOfBounds("空 PSO 指针不可解引用".into()))?;
        let block = self.block(id)?;
        let end = off
            .checked_add(len)
            .ok_or_else(|| Error::OutOfBounds("PSO 切片偏移溢出".into()))?;
        block.data.get(off..end).ok_or_else(|| {
            Error::OutOfBounds(format!(
                "PSO 块 {id} 切片 {off}..{end} 超出长度 {}",
                block.data.len()
            ))
        })
    }

    /// Returns the tail slice starting at `ptr` to the end of its owning block.
    pub fn tail_at(&self, ptr: u32) -> Result<&[u8], Error> {
        let (id, off) =
            decode_ptr(ptr).ok_or_else(|| Error::OutOfBounds("空 PSO 指针不可解引用".into()))?;
        let block = self.block(id)?;
        block.data.get(off..).ok_or_else(|| {
            Error::OutOfBounds(format!(
                "PSO 块 {id} 偏移 {off} 超出长度 {}",
                block.data.len()
            ))
        })
    }

    /// Reads a NUL-terminated Latin-1 string at `ptr`.
    pub fn cstr_at(&self, ptr: u32) -> Result<String, Error> {
        let tail = self.tail_at(ptr)?;
        let end = tail
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| Error::Format("PSO 字符串缺少 NUL 终止符".into()))?;
        Ok(tail[..end].iter().map(|&b| char::from(b)).collect())
    }

    /// Appends bytes to `block_id` and returns the encoded PSO pointer, or `0` for empty input.
    pub fn append(&mut self, block_id: u32, extra: &[u8]) -> Result<u32, Error> {
        if extra.is_empty() {
            return Ok(0);
        }
        let block = self.block_mut(block_id)?;
        let offset = block.data.len();
        let next_len = offset
            .checked_add(extra.len())
            .ok_or_else(|| Error::OutOfBounds("PSO 数据块大小溢出".into()))?;
        if next_len > MAX_BLOCK_SIZE {
            return Err(Error::OutOfBounds("PSO 数据块超出容量".into()));
        }
        block.data.extend_from_slice(extra);
        encode_ptr(block_id, offset)
    }

    /// Replaces the entire payload of `block_id`.
    pub fn replace_block(&mut self, block_id: u32, data: Vec<u8>) -> Result<(), Error> {
        if data.len() > MAX_BLOCK_SIZE {
            return Err(Error::OutOfBounds("PSO 数据块超出容量".into()));
        }
        self.block_mut(block_id)?.data = data;
        Ok(())
    }

    /// Writes a PSO dynamic array header `(ptr: u32 BE, pad: 4B, count: u16 BE, capacity: u16 BE)`.
    pub fn write_array_header(
        &mut self,
        block_id: u32,
        offset: usize,
        ptr: u32,
        count: u16,
    ) -> Result<(), Error> {
        let block = self.block_mut(block_id)?;
        let end = offset
            .checked_add(12)
            .ok_or_else(|| Error::OutOfBounds("PSO 数组头偏移溢出".into()))?;
        if end > block.data.len() {
            return Err(Error::OutOfBounds(format!(
                "PSO 数组头 {offset}..{end} 超出块 {block_id} 长度 {}",
                block.data.len()
            )));
        }
        block.data[offset..offset + 4].copy_from_slice(&ptr.to_be_bytes());
        block.data[offset + 8..offset + 10].copy_from_slice(&count.to_be_bytes());
        block.data[offset + 10..offset + 12].copy_from_slice(&count.to_be_bytes());
        Ok(())
    }

    /// Rebuilds `PSIN` and `PMAP` with 16-byte block alignment and appends `PSCH` verbatim.
    pub fn rebuild(&self) -> Result<Vec<u8>, Error> {
        let mut pmap = self.pmap.clone();
        let mut psin = Vec::with_capacity(self.orig_psin.len() + 4096);
        psin.extend_from_slice(&self.orig_psin[..16]);
        let mut length: usize = 16;
        for block in &self.blocks {
            let off_u32 = u32::try_from(length)
                .map_err(|_| Error::OutOfBounds("PSIN 重建偏移超出 u32".into()))?;
            let len_u32 = u32::try_from(block.data.len())
                .map_err(|_| Error::OutOfBounds("PSIN 块长度超出 u32".into()))?;
            pmap[block.pmap_at + 4..block.pmap_at + 8].copy_from_slice(&off_u32.to_be_bytes());
            pmap[block.pmap_at + 12..block.pmap_at + 16].copy_from_slice(&len_u32.to_be_bytes());
            psin.extend_from_slice(&block.data);
            let pad = (16 - (block.data.len() % 16)) % 16;
            psin.resize(psin.len() + pad, 0);
            length += block.data.len() + pad;
        }
        let total_u32 =
            u32::try_from(length).map_err(|_| Error::OutOfBounds("PSIN 总长度超出 u32".into()))?;
        psin[4..8].copy_from_slice(&total_u32.to_be_bytes());
        Ok(concat_sections(&psin, &pmap, &self.psch))
    }

    /// Rebuilds only the trailing block at its original offset while preserving earlier `PSIN` bytes.
    /// Matches Node `popGroups191` byte-for-byte.
    pub fn rebuild_tail(&self, tail_block_id: u32) -> Result<Vec<u8>, Error> {
        if self.psin_section.offset != 0 {
            return Err(Error::Format("PSIN 节不在文件开头".into()));
        }
        let last = self
            .blocks
            .last()
            .ok_or_else(|| Error::Format("PMAP 不含任何数据块".into()))?;
        if last.id != tail_block_id {
            return Err(Error::Format("尾块重建目标不是最后一个数据块".into()));
        }
        let tail_off = last.orig_offset as usize;
        let unpadded = tail_off
            .checked_add(last.data.len())
            .ok_or_else(|| Error::OutOfBounds("PSIN 重建长度溢出".into()))?;
        let pad = (16 - (unpadded % 16)) % 16;
        let psin_len = unpadded
            .checked_add(pad)
            .ok_or_else(|| Error::OutOfBounds("PSIN 对齐长度溢出".into()))?;

        let mut psin = vec![0u8; psin_len];
        psin[..tail_off].copy_from_slice(&self.orig_psin[..tail_off]);
        for block in &self.blocks[..self.blocks.len() - 1] {
            let start = block.orig_offset as usize;
            if block.data.len() != block.orig_len as usize {
                return Err(Error::Format(format!(
                    "尾块重建要求前置块 {} 长度不变",
                    block.id
                )));
            }
            psin[start..start + block.data.len()].copy_from_slice(&block.data);
        }
        psin[tail_off..tail_off + last.data.len()].copy_from_slice(&last.data);
        let psin_len_u32 = u32::try_from(psin_len)
            .map_err(|_| Error::OutOfBounds("PSIN 总长度超出 u32".into()))?;
        psin[4..8].copy_from_slice(&psin_len_u32.to_be_bytes());

        let mut pmap = self.pmap.clone();
        let last_len_u32 = u32::try_from(last.data.len())
            .map_err(|_| Error::OutOfBounds("PSIN 尾块长度超出 u32".into()))?;
        pmap[last.pmap_at + 12..last.pmap_at + 16].copy_from_slice(&last_len_u32.to_be_bytes());
        Ok(concat_sections(&psin, &pmap, &self.psch))
    }
}

fn concat_sections(psin: &[u8], pmap: &[u8], psch: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(psin.len() + pmap.len() + psch.len());
    out.extend_from_slice(psin);
    out.extend_from_slice(pmap);
    out.extend_from_slice(psch);
    out
}
