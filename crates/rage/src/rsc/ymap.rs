//! YMAP RSC7 resource parser and `CMapData.carGenerators` compaction helper.

use std::collections::HashSet;

use crate::crypto::joaat;

use super::{
    Error, RSC7_MAGIC, ResourceBody, body, meta::pointer as rsc_ptr, read_u16_le, read_u32_le,
    version_from_flags,
};

/// Result of compacting `CMapData.carGenerators` in a YMAP resource.
#[derive(Clone, Debug)]
pub struct YmapCarGenEdit {
    pub bytes: Vec<u8>,
    pub removed: usize,
}

/// Parsed view of `CMapData.carGenerators` metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CarGenInfo {
    pub count: usize,
    pub model_hashes: Vec<u32>,
}

struct CarGenLayout {
    array: usize,
    start: usize,
    count: usize,
    width: usize,
    model_offset: usize,
}

/// Reads the `carModel` hashes of all `CCarGen` rows in a YMAP resource container.
pub fn read_car_generators(raw: &[u8]) -> Result<CarGenInfo, Error> {
    let data = ResourceBody::decode(raw)?.data;
    let Some(layout) = locate_car_generators(&data)? else {
        return Ok(CarGenInfo {
            count: 0,
            model_hashes: Vec::new(),
        });
    };
    let mut model_hashes = Vec::with_capacity(layout.count);
    for i in 0..layout.count {
        let at = layout.start + i * layout.width;
        model_hashes.push(read_u32_le(&data, at + layout.model_offset)?);
    }
    Ok(CarGenInfo {
        count: layout.count,
        model_hashes,
    })
}

/// Removes `CCarGen` entries whose `carModel` hash is in `excluded`, compacting and zeroing the tail.
/// Preserves the 16-byte resource header verbatim. Returns `Ok(None)` when unchanged.
pub fn filter_car_generators(
    raw: &[u8],
    excluded: &HashSet<u32>,
) -> Result<Option<YmapCarGenEdit>, Error> {
    if raw.len() < 16 {
        return Err(Error::Format("车流地图：资源长度不足 16 字节".into()));
    }
    filter_car_generators_with_header(raw, &raw[..16], excluded)
}

/// Same as [`filter_car_generators`], emitting a canonical 16-byte `RSC7` header for RPF7 storage
/// while preserving `sys_flags` and `gfx_flags` verbatim.
pub fn filter_car_generators_with_flags(
    raw: &[u8],
    sys_flags: u32,
    gfx_flags: u32,
    excluded: &HashSet<u32>,
) -> Result<Option<YmapCarGenEdit>, Error> {
    let mut header = [0u8; 16];
    let version = version_from_flags(sys_flags, gfx_flags);
    header[0..4].copy_from_slice(&RSC7_MAGIC.to_le_bytes());
    header[4..8].copy_from_slice(&version.to_le_bytes());
    header[8..12].copy_from_slice(&sys_flags.to_le_bytes());
    header[12..16].copy_from_slice(&gfx_flags.to_le_bytes());
    filter_car_generators_with_header(raw, &header, excluded)
}

fn filter_car_generators_with_header(
    raw: &[u8],
    header: &[u8],
    excluded: &HashSet<u32>,
) -> Result<Option<YmapCarGenEdit>, Error> {
    let mut data = ResourceBody::decode(raw)?.data;
    let Some(layout) = locate_car_generators(&data)? else {
        return Ok(None);
    };
    let mut kept = 0usize;
    for i in 0..layout.count {
        let at = layout.start + i * layout.width;
        let hash = read_u32_le(&data, at + layout.model_offset)?;
        if excluded.contains(&hash) {
            continue;
        }
        if i != kept {
            let dst = layout.start + kept * layout.width;
            data.copy_within(at..at + layout.width, dst);
        }
        kept += 1;
    }
    if kept == layout.count {
        return Ok(None);
    }
    let tail_start = layout.start + kept * layout.width;
    let tail_end = layout.start + layout.count * layout.width;
    data[tail_start..tail_end].fill(0);
    let kept_u16 = u16::try_from(kept).map_err(|_| Error::Format("刷车点数量超出 u16".into()))?;
    data[layout.array + 8..layout.array + 10].copy_from_slice(&kept_u16.to_le_bytes());
    data[layout.array + 10..layout.array + 12].copy_from_slice(&kept_u16.to_le_bytes());
    if kept == 0 {
        data[layout.array..layout.array + 8].fill(0);
    }
    let bytes = body::encode(header, &data)?;
    Ok(Some(YmapCarGenEdit {
        bytes,
        removed: layout.count - kept,
    }))
}

fn locate_car_generators(data: &[u8]) -> Result<Option<CarGenLayout>, Error> {
    let structures = rsc_ptr(data, 0x20)?;
    let blocks = rsc_ptr(data, 0x30)?;
    let struct_count = usize::from(read_u16_le(data, 0x48)?);
    let block_count = usize::from(read_u16_le(data, 0x4c)?);

    let map_block = find_named(data, blocks, block_count, 16, "CMapData")?;
    let map_struct = find_named(data, structures, struct_count, 32, "CMapData")?;
    let cg_offset = find_field_offset(data, map_struct, "carGenerators")?;
    let array = rsc_ptr(data, map_block + 8)?
        .checked_add(cg_offset)
        .ok_or_else(|| Error::Format("车流地图：carGenerators 偏移溢出".into()))?;
    let count = usize::from(read_u16_le(data, array + 8)?);
    if count == 0 {
        return Ok(None);
    }
    let reference = read_u32_le(data, array)?;
    let block_index = ((reference & 4095) as usize)
        .checked_sub(1)
        .ok_or_else(|| Error::Format("车流地图：固定刷车点数据布局无效".into()))?;
    let block = blocks
        .checked_add(block_index * 16)
        .ok_or_else(|| Error::Format("车流地图：固定刷车点数据布局无效".into()))?;
    let rows_struct = find_named(data, structures, struct_count, 32, "CCarGen")?;
    let width = read_i32_le(data, rows_struct + 24)?;
    let model_offset = find_field_offset(data, rows_struct, "carModel")?;
    let offset = (reference >> 12) as usize;
    let start = rsc_ptr(data, block + 8)?
        .checked_add(offset)
        .ok_or_else(|| Error::Format("车流地图：固定刷车点数据布局无效".into()))?;
    let block_hash = read_u32_le(data, block)?;
    let block_len = read_u32_le(data, block + 4)? as usize;
    let width_usize = usize::try_from(width)
        .map_err(|_| Error::Format("车流地图：固定刷车点数据布局无效".into()))?;
    let total = count
        .checked_mul(width_usize)
        .ok_or_else(|| Error::Format("车流地图：固定刷车点数据布局无效".into()))?;
    if block_hash != joaat(b"CCarGen")
        || model_offset + 4 > width_usize
        || offset.checked_add(total).is_none_or(|end| end > block_len)
        || start.checked_add(total).is_none_or(|end| end > data.len())
    {
        return Err(Error::Format("车流地图：固定刷车点数据布局无效".into()));
    }
    Ok(Some(CarGenLayout {
        array,
        start,
        count,
        width: width_usize,
        model_offset,
    }))
}

fn read_i32_le(bytes: &[u8], offset: usize) -> Result<i32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Format(format!("读取 i32 越界：偏移 {offset}")))?;
    Ok(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn find_named(
    data: &[u8],
    table: usize,
    count: usize,
    width: usize,
    name: &str,
) -> Result<usize, Error> {
    let hash = joaat(name.as_bytes());
    for i in 0..count {
        let at = table
            .checked_add(i * width)
            .ok_or_else(|| Error::Format(format!("车流地图：找不到 {name}")))?;
        if read_u32_le(data, at)? == hash {
            return Ok(at);
        }
    }
    Err(Error::Format(format!("车流地图：找不到 {name}")))
}

fn find_field_offset(data: &[u8], struct_at: usize, name: &str) -> Result<usize, Error> {
    let fields = rsc_ptr(data, struct_at + 16)?;
    let count = usize::from(read_u16_le(data, struct_at + 30)?);
    let entry = find_named(data, fields, count, 16, name)?;
    let offset = read_i32_le(data, entry + 4)?;
    usize::try_from(offset).map_err(|_| Error::Format("车流地图：固定刷车点数据布局无效".into()))
}
