use std::io::Read;

use flate2::{Decompress, FlushDecompress, Status};

use super::{ArchiveNode, BLOCK, Entry, EntryKind, EntryRef, Error, latin1};

impl<'a> EntryRef<'a> {
    pub fn entry(self) -> &'a Entry {
        &self.archive.nodes[self.node].entries[self.index]
    }
    pub fn owner(self) -> &'a ArchiveNode {
        &self.archive.nodes[self.node]
    }
    pub fn nested(self) -> Option<&'a ArchiveNode> {
        self.owner()
            .children
            .get(&self.index)
            .map(|&index| &self.archive.nodes[index])
    }
    pub fn original_path(self) -> String {
        let mut offset = 0;
        let path = self.entry().path();
        path.split('/')
            .map(|part| {
                let end = offset + part.len();
                offset = end + 1;
                self.archive
                    .index
                    .get(&path[..end])
                    .map_or(part, |&(node, index)| {
                        self.archive.nodes[node].entries[index].name()
                    })
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    pub fn stored_offset(self) -> u64 {
        self.owner().base + u64::from(self.entry().block) * BLOCK
    }

    pub fn read_stored(self) -> Result<Vec<u8>, Error> {
        let length = usize::try_from(self.entry().length)
            .map_err(|_| Error::Limit(self.entry().path.clone()))?;
        self.archive.source.bytes(self.stored_offset(), length)
    }

    /// Read binary content or the original resource container bytes.
    pub fn read(self) -> Result<Vec<u8>, Error> {
        let entry = self.entry();
        if entry.is_dir() {
            return Err(Error::Format(format!("目录不可读取：{}", entry.path)));
        }
        let (bytes, expected) = self.binary_payload()?;
        if expected.is_some() {
            inflate(&entry.path, &bytes, expected)
        } else {
            Ok(bytes)
        }
    }

    /// Read up to \`limit\` decoded bytes for a preview.
    pub fn read_prefix(self, limit: usize) -> Result<Vec<u8>, Error> {
        let entry = self.entry();
        let length = entry.length.min(limit as u64) as usize;
        match entry.kind {
            EntryKind::Directory { .. } => {
                Err(Error::Format(format!("目录不可读取：{}", entry.path)))
            }
            EntryKind::Binary {
                packed: 0,
                encrypted: 0,
                ..
            }
            | EntryKind::Resource { .. } => self.archive.source.bytes(self.stored_offset(), length),
            EntryKind::Binary { .. } => {
                let (mut bytes, expected) = self.binary_payload()?;
                if expected.is_none() {
                    bytes.truncate(limit);
                    return Ok(bytes);
                }
                let mut decoded = Vec::new();
                flate2::read::DeflateDecoder::new(bytes.as_slice())
                    .take(limit as u64)
                    .read_to_end(&mut decoded)?;
                Ok(decoded)
            }
        }
    }

    /// Decode resource bodies as well as regular binary entries for logical comparison.
    pub fn read_logical(self) -> Result<Vec<u8>, Error> {
        if !matches!(self.entry().kind, EntryKind::Resource { .. }) {
            return self.read();
        }
        let mut bytes = self.read_stored()?;
        let body = self.resource_body(&mut bytes)?;
        inflate(&self.entry().path, body, None)
    }

    /// Checks a file entry's stored bytes and DEFLATE stream without retaining decompressed data.
    pub fn check_payload(self) -> Result<(), Error> {
        let entry = self.entry();
        match entry.kind {
            EntryKind::Directory { .. } => {
                Err(Error::Format(format!("目录不可读取：{}", entry.path)))
            }
            EntryKind::Resource { .. } => {
                let mut bytes = self.read_stored()?;
                inflate_to(&entry.path, self.resource_body(&mut bytes)?, None, |_| {})
            }
            EntryKind::Binary {
                packed: 0,
                encrypted: 0,
                ..
            } => {
                let mut remaining = entry.length;
                let mut offset = self.stored_offset();
                let mut buffer = vec![0; remaining.min(64 * 1024) as usize];
                while remaining > 0 {
                    let len = remaining.min(buffer.len() as u64) as usize;
                    self.archive.source.read_at(offset, &mut buffer[..len])?;
                    remaining -= len as u64;
                    offset += len as u64;
                }
                Ok(())
            }
            EntryKind::Binary { .. } => {
                let (bytes, expected) = self.binary_payload()?;
                if expected.is_some() {
                    inflate_to(&entry.path, &bytes, expected, |_| {})?;
                }
                Ok(())
            }
        }
    }

    fn binary_payload(self) -> Result<(Vec<u8>, Option<u32>), Error> {
        let entry = self.entry();
        let mut bytes = self.read_stored()?;
        if let EntryKind::Binary {
            packed,
            size,
            encrypted,
        } = entry.kind
        {
            if encrypted != 0 {
                self.archive
                    .keys()?
                    .decrypt(&mut bytes, &latin1(&entry.name)?, u64::from(size));
            }
            if packed != 0 {
                return Ok((bytes, Some(size)));
            }
        }
        Ok((bytes, None))
    }

    fn resource_body(self, bytes: &mut [u8]) -> Result<&[u8], Error> {
        let entry = self.entry();
        let body = bytes
            .get_mut(16..)
            .ok_or_else(|| Error::Format(entry.path.clone()))?;
        if entry.name.to_ascii_lowercase().ends_with(".ysc") {
            self.archive
                .keys()?
                .decrypt(body, &latin1(&entry.name)?, entry.length);
        }
        Ok(body)
    }

    pub fn stored_eq(self, other: Self) -> Result<bool, Error> {
        let cap = self.entry().length.min(256 * 1024) as usize;
        let (mut left, mut right) = (vec![0; cap], vec![0; cap]);
        self.stored_eq_with(other, &mut left, &mut right)
    }

    pub(crate) fn stored_eq_with(
        self,
        other: Self,
        left: &mut [u8],
        right: &mut [u8],
    ) -> Result<bool, Error> {
        if self.entry().length != other.entry().length {
            return Ok(false);
        }
        let mut length = self.entry().length;
        let capacity = left.len().min(right.len()).max(1);
        let (mut a, mut b) = (self.stored_offset(), other.stored_offset());
        while length != 0 {
            let count = length.min(capacity as u64) as usize;
            self.archive.source.read_at(a, &mut left[..count])?;
            other.archive.source.read_at(b, &mut right[..count])?;
            if left[..count] != right[..count] {
                return Ok(false);
            }
            a += count as u64;
            b += count as u64;
            length -= count as u64;
        }
        Ok(true)
    }
}

fn inflate(path: &str, bytes: &[u8], expected: Option<u32>) -> Result<Vec<u8>, Error> {
    let mut decoded = Vec::new();
    inflate_to(path, bytes, expected, |chunk| {
        decoded.extend_from_slice(chunk)
    })?;
    Ok(decoded)
}

fn inflate_to(
    path: &str,
    bytes: &[u8],
    expected: Option<u32>,
    mut receive: impl FnMut(&[u8]),
) -> Result<(), Error> {
    let mut decoder = Decompress::new(false);
    let limit = u64::from(expected.unwrap_or(u32::MAX));
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let (before_in, before_out) = (decoder.total_in(), decoder.total_out());
        let status = decoder
            .decompress(
                &bytes[before_in as usize..],
                &mut buffer,
                FlushDecompress::None,
            )
            .map_err(|error| Error::Format(format!("{path} 的 DEFLATE 内容无效：{error}")))?;
        let total = decoder.total_out();
        if total > limit || (status == Status::StreamEnd && expected.is_some() && total != limit) {
            return Err(Error::Format(format!("{path} 的解压长度不符")));
        }
        receive(&buffer[..(total - before_out) as usize]);
        if status == Status::StreamEnd {
            return Ok(());
        }
        if decoder.total_in() == before_in && total == before_out {
            return Err(Error::Format(format!("{path} 的 DEFLATE 数据提前结束")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_truncated_deflate_even_when_all_plaintext_is_available() {
        let stream = [0x01, 0x02, 0x00, 0xfd, 0xff, b'a', b'b'];
        assert_eq!(inflate("sample", &stream, Some(2)).unwrap(), b"ab");
        let mut unfinished = stream;
        unfinished[0] = 0;
        assert!(inflate("sample", &unfinished, Some(2)).is_err());
    }
}
