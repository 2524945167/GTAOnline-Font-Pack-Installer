//! PSO (PSIN / PMAP / PSCH) binary metadata parser and fixed-field float editor.

mod parse;
mod read;
mod rebuild;

use std::collections::BTreeMap;

use crate::crypto::joaat;
use parse::{parse_pmap, parse_psch, parse_sections, read_f32_be};

pub use rebuild::{EditableBlock, MAX_BLOCK_SIZE, PsoBuilder, decode_ptr, encode_ptr};

/// PSO member type tag for 32-bit big-endian IEEE-754 float.
pub const FLOAT_FIELD_TYPE: u8 = 7;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("PSO 文件无效：{0}")]
    Format(String),
    #[error("PSO 缺少必要的节：{0}")]
    MissingSection(&'static str),
    #[error("PSO 找不到结构：{0}")]
    MissingStruct(String),
    #[error("PSO 找不到字段：{structure}.{field}")]
    MissingField { structure: String, field: String },
    #[error("PSO 字段类型不是浮点数：{structure}.{field}（类型 {actual}）")]
    NotFloatField {
        structure: String,
        field: String,
        actual: u8,
    },
    #[error("PSO 数据越界：{0}")]
    OutOfBounds(String),
}

/// Byte span of a top-level PSO section (`PSIN`, `PMAP`, `PSCH`, etc.).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Section {
    pub tag: [u8; 4],
    pub offset: usize,
    pub len: usize,
}

/// Single data block entry from `PMAP`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DataBlock {
    pub id: u32,
    pub name_hash: u32,
    pub offset: u32,
    pub len: u32,
}

/// Single member field definition from `PSCH`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FieldDef {
    pub name_hash: u32,
    pub field_type: u8,
    pub sub_type: u8,
    pub offset: u16,
    pub ref_hash: u32,
}

/// Structure schema definition from `PSCH`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructDef {
    pub name_hash: u32,
    pub size: u32,
    pub members: Vec<FieldDef>,
}

impl StructDef {
    /// Finds a field by its JOAAT hash.
    #[must_use]
    pub fn field(&self, name_hash: u32) -> Option<&FieldDef> {
        self.members.iter().find(|m| m.name_hash == name_hash)
    }
}

/// Parsed PSO document preserving the original byte buffer for byte-identical round-trips.
#[derive(Clone, Debug)]
pub struct Pso {
    raw: Vec<u8>,
    sections: BTreeMap<[u8; 4], Section>,
    psin: Section,
    blocks: Vec<DataBlock>,
    structs: BTreeMap<u32, StructDef>,
    root_block: u32,
}

impl Pso {
    /// Parses a PSO buffer (`PSIN`, `PMAP`, `PSCH`) and validates all section/block bounds.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let sections = parse_sections(bytes)?;
        let psin = *sections.get(b"PSIN").ok_or(Error::MissingSection("PSIN"))?;
        let pmap = *sections.get(b"PMAP").ok_or(Error::MissingSection("PMAP"))?;
        let psch = *sections.get(b"PSCH").ok_or(Error::MissingSection("PSCH"))?;
        let (root_block, blocks) = parse_pmap(bytes, pmap, psin)?;
        let structs = parse_psch(bytes, psch)?;
        Ok(Self {
            raw: bytes.to_vec(),
            sections,
            psin,
            blocks,
            structs,
            root_block,
        })
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.raw
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.raw
    }

    #[must_use]
    pub fn root_block(&self) -> u32 {
        self.root_block
    }

    #[must_use]
    pub fn section(&self, tag: &[u8; 4]) -> Option<Section> {
        self.sections.get(tag).copied()
    }

    #[must_use]
    pub fn sections(&self) -> &BTreeMap<[u8; 4], Section> {
        &self.sections
    }

    #[must_use]
    pub fn blocks(&self) -> &[DataBlock] {
        &self.blocks
    }

    #[must_use]
    pub fn structs(&self) -> &BTreeMap<u32, StructDef> {
        &self.structs
    }

    #[must_use]
    pub fn struct_def(&self, name_hash: u32) -> Option<&StructDef> {
        self.structs.get(&name_hash)
    }

    /// Reads all float values of `field_name` across all `PSIN` instances of `struct_name`.
    pub fn read_floats(&self, struct_name: &str, field_name: &str) -> Result<Vec<f32>, Error> {
        let sh = joaat(struct_name.as_bytes());
        let fh = joaat(field_name.as_bytes());
        let (size, offset) = self.resolve_float_field(struct_name, sh, field_name, fh)?;
        let mut out = Vec::new();
        for at in self.instance_offsets(sh, size) {
            out.push(read_f32_be(&self.raw, at + offset)?);
        }
        Ok(out)
    }

    /// Sets one or more float fields on every instance of `struct_name`. Returns updated item count.
    pub fn set_floats(
        &mut self,
        struct_name: &str,
        fields: &[(&str, f32)],
    ) -> Result<usize, Error> {
        let sh = joaat(struct_name.as_bytes());
        let (size, targets) = self.resolve_float_targets(struct_name, sh, fields)?;
        Ok(self.apply_float_targets(sh, size, &targets, false))
    }

    /// Multiplies one or more float fields on every instance of `struct_name`. Returns updated item count.
    pub fn mul_floats(
        &mut self,
        struct_name: &str,
        factors: &[(&str, f32)],
    ) -> Result<usize, Error> {
        let sh = joaat(struct_name.as_bytes());
        let (size, targets) = self.resolve_float_targets(struct_name, sh, factors)?;
        Ok(self.apply_float_targets(sh, size, &targets, true))
    }

    /// Sets one or more float fields by JOAAT hashes. Returns updated item count.
    pub fn set_floats_by_hash(
        &mut self,
        struct_hash: u32,
        fields: &[(u32, f32)],
    ) -> Result<usize, Error> {
        self.edit_by_hash(struct_hash, fields, false)
    }

    /// Multiplies one or more float fields by JOAAT hashes. Returns updated item count.
    pub fn mul_floats_by_hash(
        &mut self,
        struct_hash: u32,
        factors: &[(u32, f32)],
    ) -> Result<usize, Error> {
        self.edit_by_hash(struct_hash, factors, true)
    }

    fn edit_by_hash(
        &mut self,
        struct_hash: u32,
        fields: &[(u32, f32)],
        multiply: bool,
    ) -> Result<usize, Error> {
        let label = format!("0x{struct_hash:08x}");
        let size = self.struct_size(&label, struct_hash)?;
        let mut resolved = Vec::with_capacity(fields.len());
        for &(fh, val) in fields {
            let (_, off) =
                self.resolve_float_field(&label, struct_hash, &format!("0x{fh:08x}"), fh)?;
            resolved.push((off, val));
        }
        Ok(self.apply_float_targets(struct_hash, size, &resolved, multiply))
    }

    fn struct_size(&self, label: &str, struct_hash: u32) -> Result<usize, Error> {
        let st = self
            .structs
            .get(&struct_hash)
            .ok_or_else(|| Error::MissingStruct(label.to_string()))?;
        let size = usize::try_from(st.size).map_err(|_| Error::Format("结构大小溢出".into()))?;
        if size == 0 {
            return Err(Error::Format(format!("结构 {label} 大小为 0")));
        }
        Ok(size)
    }

    fn resolve_float_field(
        &self,
        struct_label: &str,
        struct_hash: u32,
        field_label: &str,
        field_hash: u32,
    ) -> Result<(usize, usize), Error> {
        let st = self
            .structs
            .get(&struct_hash)
            .ok_or_else(|| Error::MissingStruct(struct_label.to_string()))?;
        let size = self.struct_size(struct_label, struct_hash)?;
        let mem = st.field(field_hash).ok_or_else(|| Error::MissingField {
            structure: struct_label.to_string(),
            field: field_label.to_string(),
        })?;
        if mem.field_type != FLOAT_FIELD_TYPE {
            return Err(Error::NotFloatField {
                structure: struct_label.to_string(),
                field: field_label.to_string(),
                actual: mem.field_type,
            });
        }
        let off = usize::from(mem.offset);
        if off.checked_add(4).is_none_or(|end| end > size) {
            return Err(Error::OutOfBounds(format!(
                "{struct_label}.{field_label} 偏移 {off} 超出结构大小 {size}"
            )));
        }
        Ok((size, off))
    }

    fn resolve_float_targets(
        &self,
        struct_name: &str,
        struct_hash: u32,
        fields: &[(&str, f32)],
    ) -> Result<(usize, Vec<(usize, f32)>), Error> {
        let size = self.struct_size(struct_name, struct_hash)?;
        let mut out = Vec::with_capacity(fields.len());
        for &(field_name, value) in fields {
            let fh = joaat(field_name.as_bytes());
            let (_, off) = self.resolve_float_field(struct_name, struct_hash, field_name, fh)?;
            out.push((off, value));
        }
        Ok((size, out))
    }

    fn instance_offsets(&self, struct_hash: u32, stride: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for blk in self.blocks.iter().filter(|b| b.name_hash == struct_hash) {
            let start = self.psin.offset + blk.offset as usize;
            let end = start + blk.len as usize;
            let mut at = start;
            while at + stride <= end {
                out.push(at);
                at += stride;
            }
        }
        out
    }

    fn apply_float_targets(
        &mut self,
        struct_hash: u32,
        stride: usize,
        targets: &[(usize, f32)],
        multiply: bool,
    ) -> usize {
        let offsets = self.instance_offsets(struct_hash, stride);
        for &at in &offsets {
            for &(field_off, operand) in targets {
                let pos = at + field_off;
                let value = if multiply {
                    let cur = f32::from_be_bytes([
                        self.raw[pos],
                        self.raw[pos + 1],
                        self.raw[pos + 2],
                        self.raw[pos + 3],
                    ]);
                    cur * operand
                } else {
                    operand
                };
                self.raw[pos..pos + 4].copy_from_slice(&value.to_be_bytes());
            }
        }
        offsets.len()
    }
}
