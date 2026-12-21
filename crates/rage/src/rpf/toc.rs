use super::{Archive, Encryption, EntryKind, Error, latin1};

impl Archive {
    /// Returns the offset and replacement header/TOC of an unencrypted archive.
    pub fn encrypt_plain_toc(&self, path: &str) -> Result<(u64, Vec<u8>), Error> {
        let node = if path.is_empty() {
            self.root()
        } else {
            self.find(path)
                .and_then(super::EntryRef::nested)
                .ok_or_else(|| Error::Missing(path.into()))?
        };
        if node.encryption == Encryption::Ng
            || node.entries.iter().any(
                |entry| matches!(entry.kind, EntryKind::Binary { encrypted, .. } if encrypted != 0),
            )
        {
            return Err(Error::Format(format!("{} 不是可转换的明文 TOC", node.name)));
        }
        let mut bytes = node.header_toc.clone();
        let name = latin1(&node.name)?;
        let keys = self.keys()?;
        keys.encrypt(&mut bytes[16..], &name, node.size)?;
        let mut checked = bytes[16..].to_vec();
        keys.decrypt(&mut checked, &name, node.size);
        if checked != node.header_toc[16..] {
            return Err(Error::Format(format!(
                "{} 的 NG TOC 往返校验失败",
                node.name
            )));
        }
        bytes[12..16].copy_from_slice(&(Encryption::Ng as u32).to_le_bytes());
        Ok((node.base, bytes))
    }
}
