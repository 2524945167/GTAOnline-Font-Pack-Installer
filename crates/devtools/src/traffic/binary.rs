use std::collections::HashMap;

use rage::{crypto::joaat, pso::Pso};

use crate::{Result, invalid};

pub fn block<'a>(pso: &'a Pso, structure: &str) -> Result<(u32, &'a [u8])> {
    let block = pso
        .blocks()
        .iter()
        .find(|block| block.name_hash == joaat(structure.as_bytes()))
        .ok_or_else(|| invalid(format!("PSO 缺少 {structure}")))?;
    Ok((block.name_hash, pso.block_bytes(block.id)?))
}

pub fn u16_at(bytes: &[u8], offset: usize) -> Result<usize> {
    Ok(usize::from(u16::from_be_bytes(field(bytes, offset)?)))
}

pub fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(field(bytes, offset)?))
}

fn field<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N]> {
    bytes
        .get(offset..)
        .and_then(|data| data.first_chunk())
        .copied()
        .ok_or_else(|| invalid(format!("PSO 字段越界：{offset}+{N}")))
}

pub fn array<'a>(
    pso: &'a Pso,
    row: &[u8],
    offset: usize,
    stride: usize,
) -> Result<std::slice::ChunksExact<'a, u8>> {
    let count = u16_at(row, offset + 8)?;
    let data = if count == 0 {
        &[]
    } else {
        pso.pointed_bytes(u32_at(row, offset)?)?
            .get(..count * stride)
            .ok_or_else(|| invalid(format!("PSO 数组越界：{count} × {stride}")))?
    };
    Ok(data.chunks_exact(stride))
}

pub fn string(pso: &Pso, row: &[u8], offset: usize) -> Result<String> {
    Ok(pso
        .pointed_string(u32_at(row, offset)?)?
        .iter()
        .copied()
        .map(char::from)
        .collect())
}

pub fn population(bytes: &[u8]) -> Result<HashMap<u32, Vec<u32>>> {
    let pso = Pso::parse(bytes)?;
    let root = pso.block_bytes(pso.root_block())?;
    array(&pso, root, 24, 40)?
        .map(|group| {
            let key = u32_at(group, 8)?;
            let models = array(&pso, group, 16, 24)?
                .map(|model| u32_at(model, 8))
                .collect::<Result<_>>()?;
            Ok((key, models))
        })
        .collect()
}
