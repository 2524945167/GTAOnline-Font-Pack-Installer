//! RSC7 resource container unpacking/repacking and YTD texture dictionary primitives.

mod body;
mod lighting;
mod meta;
mod ymap;
mod ytd;

use std::io::Write;

use flate2::{Compression, write::DeflateEncoder};

use body::ResourceBody;
pub use lighting::{
    DistantLights, DrawableLights, EmbeddedLight, LightFields, MapEntity, MapLight, YmapLights,
};
pub use ymap::{
    CarGenInfo, YmapCarGenEdit, filter_car_generators, filter_car_generators_with_flags,
    read_car_generators,
};
pub use ytd::{MipInfo, TextureInfo, Ytd};

/// Little-endian magic bytes `RSC7` (`0x37435352`).
pub const RSC7_MAGIC: u32 = 0x3743_5352;

const SHIFTS: [(u32, u32, u32); 9] = [
    (4, 1, 8),
    (5, 3, 7),
    (7, 15, 6),
    (11, 63, 5),
    (17, 127, 4),
    (24, 1, 3),
    (25, 1, 2),
    (26, 1, 1),
    (27, 1, 0),
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("RSC7 资源无效：{0}")]
    Format(String),
    #[error("RSC7 解压或压缩失败：{0}")]
    Compression(#[from] std::io::Error),
    #[error("RSC7 无法为 {0} 字节分配页布局")]
    PageLayout(usize),
    #[error("YTD 纹理不存在：{0}")]
    MissingTexture(String),
    #[error("YTD 纹理 {texture} 不存在 mip 级 {level}")]
    MissingMip { texture: String, level: u8 },
    #[error("YTD 纹理 {texture} mip {level} 字节长度不符：期望 {expected}，实际 {actual}")]
    MipLengthMismatch {
        texture: String,
        level: u8,
        expected: usize,
        actual: usize,
    },
    #[error("YTD 纹理 {texture} 使用了不支持的格式 0x{format:02x}")]
    UnsupportedTextureFormat { texture: String, format: u8 },
}

/// Decodes the page sizes encoded in an RSC7 `sys_flags` or `gfx_flags` word.
#[must_use]
pub fn pages(flags: u32) -> Vec<usize> {
    let base = 0x200usize << (flags & 15);
    let mut out = Vec::new();
    for &(bit, mask, shift) in &SHIFTS {
        let count = (flags >> bit) & mask;
        let page_size = base << shift;
        for _ in 0..count {
            out.push(page_size);
        }
    }
    out
}

/// Returns total byte capacity of a segment described by `flags`.
#[must_use]
pub fn segment_size(flags: u32) -> usize {
    pages(flags).into_iter().sum()
}

/// Derives the RSC7 resource version byte from the high nibbles of `sys_flags` and `gfx_flags`.
#[must_use]
pub fn version_from_flags(sys_flags: u32, gfx_flags: u32) -> u32 {
    ((gfx_flags >> 28) & 15) | (((sys_flags >> 28) & 15) << 4)
}

/// Computes minimal RSC7 segment flags that hold at least `size` bytes, preserving top 4 version bits of `keep`.
pub fn flags_for_size(size: usize, keep: u32) -> Result<u32, Error> {
    for shift in 0..16u32 {
        let base = 0x200usize << shift;
        let need = size.div_ceil(base);
        let mut rest = need;
        let mut flags = shift | (keep & 0xf000_0000);
        for &(bit, mask, sh) in &SHIFTS {
            let unit = 1usize << sh;
            let count = (rest / unit).min(mask as usize);
            flags |= (count as u32) << bit;
            rest -= count * unit;
        }
        if rest > 0 {
            let Some(&(bit, mask, _)) = SHIFTS
                .iter()
                .rev()
                .find(|&&(_, _, sh)| (1usize << sh) >= rest)
            else {
                continue;
            };
            let current = (flags >> bit) & mask;
            if current + 1 > mask {
                continue;
            }
            flags += 1 << bit;
        }
        if segment_size(flags) >= size {
            return Ok(flags);
        }
    }
    Err(Error::PageLayout(size))
}

/// Unpacked RSC7 resource container with `sys` and `gfx` virtual memory segments.
/// Retains the original container bytes until mutated so unmodified writes are byte-identical.
#[derive(Clone, Debug)]
pub struct Rsc7 {
    version: u32,
    sys_flags: u32,
    gfx_flags: u32,
    sys: Vec<u8>,
    gfx: Vec<u8>,
    raw: Option<Vec<u8>>,
}

impl Rsc7 {
    /// Parses a standalone RSC7 container starting with the 16-byte `RSC7` header.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < 16 {
            return Err(Error::Format("容器长度不足 16 字节".into()));
        }
        if read_u32_le(bytes, 0)? != RSC7_MAGIC {
            return Err(Error::Format("文件头不是 RSC7".into()));
        }
        let version = read_u32_le(bytes, 4)?;
        let sys_flags = read_u32_le(bytes, 8)?;
        let gfx_flags = read_u32_le(bytes, 12)?;
        Self::decode_body(bytes, version, sys_flags, gfx_flags)
    }

    /// Parses an RPF resource payload using the TOC's `sys_flags` and `gfx_flags`.
    /// The first 16 bytes in RPF-stored resources may carry encrypted headers rather than plain `RSC7`.
    pub fn parse_with_flags(bytes: &[u8], sys_flags: u32, gfx_flags: u32) -> Result<Self, Error> {
        if bytes.len() < 16 {
            return Err(Error::Format("容器长度不足 16 字节".into()));
        }
        let version = version_from_flags(sys_flags, gfx_flags);
        Self::decode_body(bytes, version, sys_flags, gfx_flags)
    }

    /// Builds a new RSC7 container from explicit segments, zero-padding up to segment capacities.
    pub fn from_segments(
        version: u32,
        sys_flags: u32,
        gfx_flags: u32,
        mut sys: Vec<u8>,
        mut gfx: Vec<u8>,
    ) -> Result<Self, Error> {
        let sys_cap = segment_size(sys_flags);
        let gfx_cap = segment_size(gfx_flags);
        if sys.len() > sys_cap || gfx.len() > gfx_cap {
            return Err(Error::Format("段数据长度超过 flags 声明的容量".into()));
        }
        sys.resize(sys_cap, 0);
        gfx.resize(gfx_cap, 0);
        Ok(Self {
            version,
            sys_flags,
            gfx_flags,
            sys,
            gfx,
            raw: None,
        })
    }

    fn decode_body(
        bytes: &[u8],
        version: u32,
        sys_flags: u32,
        gfx_flags: u32,
    ) -> Result<Self, Error> {
        let sys_len = segment_size(sys_flags);
        let gfx_len = segment_size(gfx_flags);
        let need = sys_len
            .checked_add(gfx_len)
            .ok_or_else(|| Error::Format("段大小相加溢出".into()))?;
        let decoded = ResourceBody::decode(bytes)?.data;
        if decoded.len() < need {
            return Err(Error::Format(format!(
                "解压后长度 {} 小于期望段总长 {}",
                decoded.len(),
                need
            )));
        }
        let sys = decoded[..sys_len].to_vec();
        let gfx = decoded[sys_len..need].to_vec();
        Ok(Self {
            version,
            sys_flags,
            gfx_flags,
            sys,
            gfx,
            raw: Some(bytes.to_vec()),
        })
    }

    #[must_use]
    pub fn version(&self) -> u32 {
        self.version
    }

    #[must_use]
    pub fn sys_flags(&self) -> u32 {
        self.sys_flags
    }

    #[must_use]
    pub fn gfx_flags(&self) -> u32 {
        self.gfx_flags
    }

    #[must_use]
    pub fn sys(&self) -> &[u8] {
        &self.sys
    }

    #[must_use]
    pub fn gfx(&self) -> &[u8] {
        &self.gfx
    }

    /// Mutable access to the `sys` segment; marks the container modified so `to_bytes` re-encodes it.
    pub fn sys_mut(&mut self) -> &mut [u8] {
        self.raw = None;
        &mut self.sys
    }

    /// Mutable access to the `gfx` segment; marks the container modified so `to_bytes` re-encodes it.
    pub fn gfx_mut(&mut self) -> &mut [u8] {
        self.raw = None;
        &mut self.gfx
    }

    /// Serializes back to a 16-byte `RSC7` header plus level-9 raw deflate payload.
    /// Unmodified containers return their original bytes verbatim.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        if let Some(raw) = &self.raw {
            return Ok(raw.clone());
        }
        let sys_cap = segment_size(self.sys_flags);
        let gfx_cap = segment_size(self.gfx_flags);
        if self.sys.len() > sys_cap || self.gfx.len() > gfx_cap {
            return Err(Error::Format("段数据长度超过 flags 容量".into()));
        }
        let mut out = Vec::with_capacity(16 + (self.sys.len() + self.gfx.len()) / 2);
        out.extend_from_slice(&RSC7_MAGIC.to_le_bytes());
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&self.sys_flags.to_le_bytes());
        out.extend_from_slice(&self.gfx_flags.to_le_bytes());

        let mut encoder = DeflateEncoder::new(out, Compression::best());
        encoder.write_all(&self.sys)?;
        write_zeros(&mut encoder, sys_cap - self.sys.len())?;
        encoder.write_all(&self.gfx)?;
        write_zeros(&mut encoder, gfx_cap - self.gfx.len())?;
        Ok(encoder.finish()?)
    }
}

fn write_zeros<W: Write>(writer: &mut W, mut count: usize) -> Result<(), std::io::Error> {
    const ZERO_BUF: [u8; 4096] = [0u8; 4096];
    while count > 0 {
        let chunk = count.min(ZERO_BUF.len());
        writer.write_all(&ZERO_BUF[..chunk])?;
        count -= chunk;
    }
    Ok(())
}

pub(super) fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| Error::Format(format!("读取 u16 越界：偏移 {offset}")))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

pub(super) fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Format(format!("读取 u32 越界：偏移 {offset}")))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub(super) fn read_u64_le(bytes: &[u8], offset: usize) -> Result<u64, Error> {
    let slice = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| Error::Format(format!("读取 u64 越界：偏移 {offset}")))?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}
