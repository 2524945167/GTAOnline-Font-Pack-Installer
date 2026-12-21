use super::{Error, Pso, decode_ptr};

impl Pso {
    /// Returns a complete PSIN block by its one-based PMAP ID.
    pub fn block_bytes(&self, id: u32) -> Result<&[u8], Error> {
        let block = id
            .checked_sub(1)
            .and_then(|i| self.blocks.get(i as usize))
            .ok_or_else(|| Error::OutOfBounds(format!("PSO 块 {id}")))?;
        let start = self.psin.offset + block.offset as usize;
        Ok(&self.raw[start..start + block.len as usize])
    }

    /// Resolves a packed pointer and bounds the result to its target PSIN block.
    pub fn pointed_bytes(&self, pointer: u32) -> Result<&[u8], Error> {
        let (id, offset) =
            decode_ptr(pointer).ok_or_else(|| Error::OutOfBounds("PSO 空指针".into()))?;
        self.block_bytes(id)?
            .get(offset..)
            .ok_or_else(|| Error::OutOfBounds(format!("PSO 指针 0x{pointer:08x}")))
    }

    /// Resolves a pointer to a NUL-terminated string in its target block.
    pub fn pointed_string(&self, pointer: u32) -> Result<&[u8], Error> {
        let bytes = self.pointed_bytes(pointer)?;
        let end = bytes
            .iter()
            .position(|&byte| byte == 0)
            .ok_or_else(|| Error::Format("PSO 字符串缺少 NUL 终止符".into()))?;
        Ok(&bytes[..end])
    }
}

#[cfg(test)]
mod tests {
    use crate::pso::{DataBlock, Pso, Section, encode_ptr};

    #[test]
    fn pointers_remain_within_their_block() {
        let pso = Pso {
            raw: b"xxxxxred\0blue\0".to_vec(),
            sections: Default::default(),
            psin: Section {
                tag: *b"PSIN",
                offset: 5,
                len: 9,
            },
            blocks: vec![
                DataBlock {
                    id: 1,
                    name_hash: 0,
                    offset: 0,
                    len: 4,
                },
                DataBlock {
                    id: 2,
                    name_hash: 0,
                    offset: 4,
                    len: 4,
                },
            ],
            structs: Default::default(),
            root_block: 1,
        };
        assert_eq!(pso.pointed_string(1).ok(), Some(b"red".as_slice()));
        assert_eq!(
            pso.pointed_bytes(encode_ptr(1, 2).unwrap_or_default()).ok(),
            Some(b"d\0".as_slice())
        );
        assert!(pso.pointed_string(2).is_err());
        assert!(pso.pointed_bytes(0).is_err());
        assert!(
            pso.pointed_bytes(encode_ptr(1, 5).unwrap_or_default())
                .is_err()
        );
    }
}
