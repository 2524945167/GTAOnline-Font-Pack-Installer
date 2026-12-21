use std::collections::HashMap;

use crate::crypto::joaat;

use super::{Error, read_u16_le, read_u32_le};

struct Structure {
    size: usize,
    fields: HashMap<u32, usize>,
}

struct Block {
    name: u32,
    size: usize,
    start: usize,
}

pub(super) struct Meta {
    structures: HashMap<u32, Structure>,
    blocks: Vec<Block>,
}

pub(super) fn pointer(data: &[u8], at: usize) -> Result<usize, Error> {
    Ok((read_u32_le(data, at)? & 0x0fff_ffff) as usize)
}

fn size(data: &[u8], at: usize) -> Result<usize, Error> {
    let value = read_u32_le(data, at)? as i32;
    usize::try_from(value).map_err(|_| Error::Format(format!("Meta 长度或偏移无效：{at}")))
}

impl Meta {
    pub fn parse(data: &[u8]) -> Result<Self, Error> {
        let structures = pointer(data, 0x20)?;
        let blocks = pointer(data, 0x30)?;
        let mut layout = Self {
            structures: HashMap::new(),
            blocks: Vec::new(),
        };
        for i in 0..usize::from(read_u16_le(data, 0x48)?) {
            let at = structures + i * 32;
            let fields = pointer(data, at + 16)?;
            let mut offsets = HashMap::new();
            for j in 0..usize::from(read_u16_le(data, at + 30)?) {
                let field = fields + j * 16;
                let offset = read_u32_le(data, field + 4)? as i32;
                if let Ok(offset) = usize::try_from(offset) {
                    offsets.entry(read_u32_le(data, field)?).or_insert(offset);
                }
            }
            layout.structures.insert(
                read_u32_le(data, at)?,
                Structure {
                    size: size(data, at + 24)?,
                    fields: offsets,
                },
            );
        }
        for i in 0..usize::from(read_u16_le(data, 0x4c)?) {
            let at = blocks + i * 16;
            layout.blocks.push(Block {
                name: read_u32_le(data, at)?,
                size: size(data, at + 4)?,
                start: pointer(data, at + 8)?,
            });
        }
        Ok(layout)
    }

    pub fn field(&self, structure: &str, field: &str) -> Option<usize> {
        self.structures
            .get(&joaat(structure.as_bytes()))?
            .fields
            .get(&joaat(field.as_bytes()))
            .copied()
    }

    pub fn require(&self, structure: &str, field: &str) -> Result<usize, Error> {
        self.field(structure, field)
            .ok_or_else(|| Error::Format(format!("Meta 缺少字段 {structure}.{field}")))
    }

    pub fn width(&self, structure: &str) -> Option<usize> {
        self.structures
            .get(&joaat(structure.as_bytes()))
            .map(|item| item.size)
            .filter(|&width| width != 0)
    }

    pub fn items(&self, structure: &str) -> impl Iterator<Item = usize> + '_ {
        let name = joaat(structure.as_bytes());
        let width = self.width(structure);
        self.blocks
            .iter()
            .filter(move |item| item.name == name)
            .flat_map(move |item| {
                let count = width.map_or(0, |width| item.size / width);
                (0..count).map(move |i| item.start + i * width.unwrap_or(0))
            })
    }

    fn block(&self, reference: u32) -> Option<&Block> {
        self.blocks
            .get(((reference & 0xfff) as usize).checked_sub(1)?)
    }

    pub fn block_name(&self, reference: u32) -> Option<u32> {
        Some(self.block(reference)?.name)
    }

    pub fn block_at(&self, reference: u32) -> Result<usize, Error> {
        self.block(reference)
            .map(|item| item.start + (reference >> 12) as usize)
            .ok_or_else(|| Error::Format(format!("Meta 数据块引用无效：{reference:#x}")))
    }

    pub fn array(&self, data: &[u8], at: usize) -> Result<(usize, usize), Error> {
        let count = usize::from(read_u16_le(data, at + 8)?);
        let base = if count == 0 {
            0
        } else {
            self.block_at(read_u32_le(data, at)?)?
        };
        Ok((base, count))
    }
}
