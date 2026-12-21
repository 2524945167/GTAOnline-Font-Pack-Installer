//! Scaleform GFX and SWF movie containers.

mod compact;
mod font3;
mod reader;
mod text;

use std::io::{Read, Write};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};

pub use compact::{
    CompactBuilder, CompactFont, CompactOutlines, Contour, FontMetrics, Glyph, Outline, Segment,
    encode_compact,
};
pub use font3::{Font3, Font3Glyph, Font3Layout};
pub use text::{EditText, StaticText, TextGlyph, TextRecord};

pub const DEFINE_EDIT_TEXT: u16 = 37;
pub const COMPACT_FONT: u16 = 1005;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("GFX 字段截断：{0}")]
    Truncated(&'static str),
    #[error("GFX 格式无效：{0}")]
    Format(&'static str),
    #[error("GFX 数值超过格式范围：{0}")]
    Limit(&'static str),
    #[error("GFX 压缩层错误：{0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub code: u16,
    pub body: Vec<u8>,
    pub long: bool,
}

impl Tag {
    pub fn new(code: u16, body: Vec<u8>) -> Self {
        Self {
            code,
            body,
            long: true,
        }
    }

    pub fn character_id(&self) -> Option<u16> {
        self.body.first_chunk().copied().map(u16::from_le_bytes)
    }

    pub fn header_len(&self) -> usize {
        if self.long || self.body.len() >= 63 {
            6
        } else {
            2
        }
    }

    pub fn read(input: &mut &[u8]) -> Result<Self, Error> {
        let mut read = reader::Reader::new(input);
        let header = read.u16()?;
        let code = header >> 6;
        let long = header & 63 == 63;
        let len = if long {
            read.u32()? as usize
        } else {
            usize::from(header & 63)
        };
        if code == 0 && len != 0 {
            return Err(Error::Format("End 标签含有数据"));
        }
        let body = read.take(len)?.to_vec();
        *input = read.rest();
        Ok(Self { code, body, long })
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<(), Error> {
        if self.code > 1023 {
            return Err(Error::Limit("标签类型"));
        }
        let len = u32::try_from(self.body.len()).map_err(|_| Error::Limit("标签长度"))?;
        let long = self.long || len >= 63;
        let head = self.code << 6 | if long { 63 } else { len as u16 };
        out.extend(head.to_le_bytes());
        if long {
            out.extend(len.to_le_bytes());
        }
        out.extend(&self.body);
        Ok(())
    }
}

pub struct Movie {
    original: Vec<u8>,
    decoded: Vec<u8>,
    header_end: usize,
    trailing: Vec<u8>,
    pub tags: Vec<Tag>,
}

impl Movie {
    pub fn header_len(&self) -> usize {
        self.header_end
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let head = bytes.get(..8).ok_or(Error::Truncated("文件头"))?;
        let declared = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if !(13..=512 * 1024 * 1024).contains(&declared) {
            return Err(Error::Limit("影片长度"));
        }
        let decoded = match &head[..3] {
            b"GFX" | b"FWS" => bytes.to_vec(),
            b"CFX" | b"CWS" => {
                let mut out = head.to_vec();
                ZlibDecoder::new(&bytes[8..])
                    .take(declared as u64 - 7)
                    .read_to_end(&mut out)?;
                out
            }
            _ => return Err(Error::Format("未知签名")),
        };
        if decoded.len() != declared {
            return Err(Error::Format("声明长度与解压长度不符"));
        }
        let header_end = 8 + rect_len(&decoded[8..])? + 4;
        let (tags, trailing) =
            parse_tags(decoded.get(header_end..).ok_or(Error::Truncated("帧头"))?)?;
        Ok(Self {
            original: bytes.into(),
            decoded,
            header_end,
            trailing,
            tags,
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.encode_layer(self.original[0] == b'C', Compression::best())
    }

    pub fn encode_with(&self, compressed: bool) -> Result<Vec<u8>, Error> {
        self.encode_layer(compressed, Compression::default())
    }

    fn encode_layer(&self, compressed: bool, level: Compression) -> Result<Vec<u8>, Error> {
        let mut out = self.decoded[..self.header_end].to_vec();
        for tag in &self.tags {
            tag.write(&mut out)?;
        }
        out.extend(&self.trailing);
        let len = u32::try_from(out.len()).map_err(|_| Error::Limit("影片长度"))?;
        out[4..8].copy_from_slice(&len.to_le_bytes());
        if out == self.decoded && compressed == (self.original[0] == b'C') {
            return Ok(self.original.clone());
        }
        if compressed {
            out[0] = b'C';
            let mut writer = ZlibEncoder::new(out[..8].to_vec(), level);
            writer.write_all(&out[8..])?;
            return Ok(writer.finish()?);
        }
        out[0] = if &out[1..3] == b"FX" { b'G' } else { b'F' };
        Ok(out)
    }
}

fn parse_tags(mut bytes: &[u8]) -> Result<(Vec<Tag>, Vec<u8>), Error> {
    let mut tags = Vec::new();
    loop {
        let tag = Tag::read(&mut bytes)?;
        let end = tag.code == 0;
        tags.push(tag);
        if end {
            return Ok((tags, bytes.to_vec()));
        }
    }
}

pub fn rect_len(bytes: &[u8]) -> Result<usize, Error> {
    let first = bytes.first().ok_or(Error::Truncated("RECT"))?;
    let len = (5 + 4 * usize::from(first >> 3)).div_ceil(8);
    if bytes.len() < len {
        return Err(Error::Truncated("RECT"));
    }
    Ok(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_truncated_and_oversized_tags() {
        assert!(Movie::parse(b"CFX").is_err());
        assert!(parse_tags(&[0x7f, 0, 0xff, 0xff, 0xff, 0xff]).is_err());
        assert!(parse_tags(&[1, 0, 0]).is_err());
        assert!(parse_tags(&[0, 0]).is_ok());
    }

    #[test]
    fn preserves_original_compression_and_tag_headers() {
        let mut plain = b"GFX\x09\x11\0\0\0\0\0\0\0\0\x40\0\0\0".to_vec();
        let len = plain.len() as u32;
        plain[4..8].copy_from_slice(&len.to_le_bytes());
        let a = Movie::parse(&plain).unwrap();
        assert_eq!(a.encode().unwrap(), plain);
        let compressed = a.encode_with(true).unwrap();
        assert_eq!(
            Movie::parse(&compressed).unwrap().encode().unwrap(),
            compressed
        );
        assert_eq!(
            Movie::parse(&compressed)
                .unwrap()
                .encode_with(false)
                .unwrap(),
            plain
        );
    }
}
