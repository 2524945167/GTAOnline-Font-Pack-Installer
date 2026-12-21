use std::collections::BTreeMap;

use super::{DataBlock, Error, FieldDef, Section, StructDef};

pub(super) fn parse_sections(bytes: &[u8]) -> Result<BTreeMap<[u8; 4], Section>, Error> {
    if bytes.len() < 8 {
        return Err(Error::Format("文件长度不足 8 字节".into()));
    }
    let mut map = BTreeMap::new();
    let mut offset = 0usize;
    while offset + 8 <= bytes.len() {
        let tag = [
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ];
        let len = read_u32_be(bytes, offset + 4)? as usize;
        if len < 8 {
            return Err(Error::Format(format!("节长度无效：{len}")));
        }
        let end = offset
            .checked_add(len)
            .ok_or_else(|| Error::OutOfBounds("节偏移溢出".into()))?;
        if end > bytes.len() {
            return Err(Error::OutOfBounds(format!(
                "节结束位置 {end} 超出文件长度 {}",
                bytes.len()
            )));
        }
        map.insert(tag, Section { tag, offset, len });
        offset = end;
    }
    Ok(map)
}

pub(super) fn parse_pmap(
    bytes: &[u8],
    pmap: Section,
    psin: Section,
) -> Result<(u32, Vec<DataBlock>), Error> {
    if pmap.len < 16 {
        return Err(Error::Format("PMAP 节长度不足 16 字节".into()));
    }
    let root_block = read_u32_be(bytes, pmap.offset + 8)?;
    let count = usize::from(read_u16_be(bytes, pmap.offset + 12)?);
    let need = count
        .checked_mul(16)
        .and_then(|n| 16usize.checked_add(n))
        .ok_or_else(|| Error::OutOfBounds("PMAP 长度溢出".into()))?;
    if need > pmap.len {
        return Err(Error::OutOfBounds("PMAP 块表超出节边界".into()));
    }
    let psin_end = psin.offset + psin.len;
    let mut blocks = Vec::with_capacity(count);
    for i in 0..count {
        let base = pmap.offset + 16 + i * 16;
        let name_hash = read_u32_be(bytes, base)?;
        let offset = read_u32_be(bytes, base + 4)?;
        let len = read_u32_be(bytes, base + 12)?;
        let abs_end = psin
            .offset
            .checked_add(offset as usize)
            .and_then(|s| s.checked_add(len as usize))
            .ok_or_else(|| Error::OutOfBounds("PSIN 块偏移溢出".into()))?;
        if abs_end > psin_end {
            return Err(Error::OutOfBounds(format!(
                "PSIN 块 {} 超出 PSIN 节边界",
                i + 1
            )));
        }
        blocks.push(DataBlock {
            id: (i + 1) as u32,
            name_hash,
            offset,
            len,
        });
    }
    Ok((root_block, blocks))
}

pub(super) fn parse_psch(bytes: &[u8], psch: Section) -> Result<BTreeMap<u32, StructDef>, Error> {
    if psch.len < 12 {
        return Err(Error::Format("PSCH 节长度不足 12 字节".into()));
    }
    let count = read_u32_be(bytes, psch.offset + 8)? as usize;
    let table_end = count
        .checked_mul(8)
        .and_then(|n| 12usize.checked_add(n))
        .ok_or_else(|| Error::OutOfBounds("PSCH 索引表溢出".into()))?;
    if table_end > psch.len {
        return Err(Error::OutOfBounds("PSCH 索引表超出节边界".into()));
    }
    let psch_end = psch.offset + psch.len;
    let mut structs = BTreeMap::new();
    for i in 0..count {
        let entry = psch.offset + 12 + i * 8;
        let name_hash = read_u32_be(bytes, entry)?;
        let rel = read_u32_be(bytes, entry + 4)? as usize;
        let at = psch
            .offset
            .checked_add(rel)
            .ok_or_else(|| Error::OutOfBounds("PSCH 结构偏移溢出".into()))?;
        if let Some(def) = parse_struct_def(bytes, name_hash, at, psch_end)? {
            structs.insert(name_hash, def);
        }
    }
    Ok(structs)
}

fn parse_struct_def(
    bytes: &[u8],
    name_hash: u32,
    at: usize,
    psch_end: usize,
) -> Result<Option<StructDef>, Error> {
    if at + 4 > psch_end {
        return Err(Error::OutOfBounds("PSCH 结构头超出节边界".into()));
    }
    let header = read_u32_be(bytes, at)?;
    // Non-zero high byte marks enum definitions; skip them like Node `parsePso`.
    if (header >> 24) != 0 {
        return Ok(None);
    }
    let members_count = (header & 0xffff) as usize;
    let def_end = at
        .checked_add(12)
        .and_then(|v| v.checked_add(members_count.checked_mul(12)?))
        .ok_or_else(|| Error::OutOfBounds("PSCH 字段表溢出".into()))?;
    if def_end > psch_end {
        return Err(Error::OutOfBounds("PSCH 字段表超出节边界".into()));
    }
    let size = read_u32_be(bytes, at + 4)?;
    let mut members = Vec::with_capacity(members_count);
    for k in 0..members_count {
        let e = at + 12 + k * 12;
        members.push(FieldDef {
            name_hash: read_u32_be(bytes, e)?,
            field_type: bytes[e + 4],
            sub_type: bytes[e + 5],
            offset: read_u16_be(bytes, e + 6)?,
            ref_hash: read_u32_be(bytes, e + 8)?,
        });
    }
    Ok(Some(StructDef {
        name_hash,
        size,
        members,
    }))
}

fn read_u16_be(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| Error::OutOfBounds(format!("读取 u16 越界：偏移 {offset}")))?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_be(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::OutOfBounds(format!("读取 u32 越界：偏移 {offset}")))?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub(super) fn read_f32_be(bytes: &[u8], offset: usize) -> Result<f32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::OutOfBounds(format!("读取 f32 越界：偏移 {offset}")))?;
    Ok(f32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
