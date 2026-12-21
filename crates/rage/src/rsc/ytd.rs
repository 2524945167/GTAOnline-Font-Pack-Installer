//! Gen9 YTD texture dictionary parsing and mip-level byte editing primitives.

use super::{Error, Rsc7, read_u16_le, read_u32_le, read_u64_le};

const SYS_BASE: u64 = 0x5000_0000;
const GFX_BASE: u64 = 0x6000_0000;

/// Location and dimensions of a single mip level inside the RSC7 `gfx` segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MipInfo {
    pub level: u8,
    pub width: u16,
    pub height: u16,
    pub offset: usize,
    pub len: usize,
}

/// Metadata and mip layout of a single Gen9 texture inside a YTD dictionary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextureInfo {
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub format: u8,
    pub block_dim: u16,
    pub block_bytes: usize,
    pub mips: Vec<MipInfo>,
}

impl TextureInfo {
    #[must_use]
    pub fn mip(&self, level: u8) -> Option<&MipInfo> {
        self.mips.get(usize::from(level))
    }

    #[must_use]
    pub fn mip_count(&self) -> u8 {
        self.mips.len() as u8
    }
}

/// Parsed Gen9 YTD texture dictionary backed by an `Rsc7` container.
#[derive(Clone, Debug)]
pub struct Ytd {
    rsc: Rsc7,
    textures: Vec<TextureInfo>,
}

impl Ytd {
    /// Parses a standalone RSC7 YTD container.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        Self::from_rsc(Rsc7::parse(bytes)?)
    }

    /// Parses an RPF-stored YTD resource using the TOC `sys_flags` and `gfx_flags`.
    pub fn parse_with_flags(bytes: &[u8], sys_flags: u32, gfx_flags: u32) -> Result<Self, Error> {
        Self::from_rsc(Rsc7::parse_with_flags(bytes, sys_flags, gfx_flags)?)
    }

    /// Parses texture metadata and mip byte ranges from an already unpacked `Rsc7`.
    pub fn from_rsc(rsc: Rsc7) -> Result<Self, Error> {
        let textures = parse_textures(rsc.sys(), rsc.gfx().len())?;
        Ok(Self { rsc, textures })
    }

    #[must_use]
    pub fn textures(&self) -> &[TextureInfo] {
        &self.textures
    }

    /// Finds a texture by ASCII case-insensitive name.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&TextureInfo> {
        self.textures
            .iter()
            .find(|tex| tex.name.eq_ignore_ascii_case(name))
    }

    /// Returns the raw pixel/block bytes for a texture's mip level inside `gfx`.
    pub fn mip_bytes(&self, texture_name: &str, level: u8) -> Result<&[u8], Error> {
        let mip = self.locate_mip(texture_name, level)?;
        Ok(&self.rsc.gfx()[mip.offset..mip.offset + mip.len])
    }

    /// Returns mutable raw bytes for a texture's mip level, marking the container modified.
    pub fn mip_bytes_mut(&mut self, texture_name: &str, level: u8) -> Result<&mut [u8], Error> {
        let mip = self.locate_mip(texture_name, level)?;
        Ok(&mut self.rsc.gfx_mut()[mip.offset..mip.offset + mip.len])
    }

    /// Replaces the raw bytes of a texture's mip level (must match the mip's exact byte length).
    pub fn write_mip(&mut self, texture_name: &str, level: u8, data: &[u8]) -> Result<(), Error> {
        let mip = self.locate_mip(texture_name, level)?;
        if data.len() != mip.len {
            return Err(Error::MipLengthMismatch {
                texture: texture_name.to_string(),
                level,
                expected: mip.len,
                actual: data.len(),
            });
        }
        self.rsc.gfx_mut()[mip.offset..mip.offset + mip.len].copy_from_slice(data);
        Ok(())
    }

    #[must_use]
    pub fn rsc(&self) -> &Rsc7 {
        &self.rsc
    }

    #[must_use]
    pub fn into_rsc(self) -> Rsc7 {
        self.rsc
    }

    /// Serializes the YTD back to an RSC7 container (byte-identical if unmodified).
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        self.rsc.to_bytes()
    }

    fn locate_mip(&self, texture_name: &str, level: u8) -> Result<MipInfo, Error> {
        let tex = self
            .find(texture_name)
            .ok_or_else(|| Error::MissingTexture(texture_name.to_string()))?;
        tex.mip(level).copied().ok_or_else(|| Error::MissingMip {
            texture: texture_name.to_string(),
            level,
        })
    }
}

fn parse_textures(sys: &[u8], gfx_len: usize) -> Result<Vec<TextureInfo>, Error> {
    if sys.len() < 0x3a {
        return Err(Error::Format("YTD sys 段长度不足".into()));
    }
    let table_ptr = sys_ptr(sys, 0x30)?;
    let count = usize::from(read_u16_le(sys, 0x38)?);
    let table_end = table_ptr
        .checked_add(
            count
                .checked_mul(8)
                .ok_or_else(|| Error::Format("YTD 纹理数量溢出".into()))?,
        )
        .ok_or_else(|| Error::Format("YTD 纹理指针表偏移溢出".into()))?;
    if table_end > sys.len() {
        return Err(Error::Format("YTD 纹理指针表超出 sys 段边界".into()));
    }

    let mut textures = Vec::with_capacity(count);
    for i in 0..count {
        let tex_ptr = sys_ptr(sys, table_ptr + i * 8)?;
        textures.push(parse_single_texture(sys, tex_ptr, gfx_len)?);
    }
    Ok(textures)
}

fn parse_single_texture(sys: &[u8], tex_ptr: usize, gfx_len: usize) -> Result<TextureInfo, Error> {
    if tex_ptr.checked_add(0x40).is_none_or(|end| end > sys.len()) {
        return Err(Error::Format("YTD 纹理头超出 sys 段边界".into()));
    }
    let name_ptr = sys_ptr(sys, tex_ptr + 0x28)?;
    let name = read_cstr_latin1(sys, name_ptr)?;
    let width = read_u16_le(sys, tex_ptr + 0x18)?;
    let height = read_u16_le(sys, tex_ptr + 0x1a)?;
    let format = sys[tex_ptr + 0x1f];
    let mip_count = sys[tex_ptr + 0x22];
    let header_stride = read_u32_le(sys, tex_ptr + 12)?;
    let (block_dim, block_bytes) =
        format_layout(format, header_stride).ok_or_else(|| Error::UnsupportedTextureFormat {
            texture: name.clone(),
            format,
        })?;

    let mut cursor = gfx_ptr(sys, tex_ptr + 0x38)?;
    let mut mips = Vec::with_capacity(usize::from(mip_count));
    for level in 0..mip_count {
        let shift = u32::from(level).min(15);
        let lw = (width >> shift).max(1);
        let lh = (height >> shift).max(1);
        let bx = usize::from(lw.div_ceil(block_dim).max(1));
        let by = usize::from(lh.div_ceil(block_dim).max(1));
        let len = bx
            .checked_mul(by)
            .and_then(|blocks| blocks.checked_mul(block_bytes))
            .ok_or_else(|| Error::Format(format!("YTD 纹理 {name} mip {level} 大小溢出")))?;
        let end = cursor
            .checked_add(len)
            .ok_or_else(|| Error::Format(format!("YTD 纹理 {name} mip {level} 偏移溢出")))?;
        if end > gfx_len {
            return Err(Error::Format(format!(
                "YTD 纹理 {name} mip {level} 超出 gfx 段边界（{end} > {gfx_len}）"
            )));
        }
        mips.push(MipInfo {
            level,
            width: lw,
            height: lh,
            offset: cursor,
            len,
        });
        cursor = end;
    }

    Ok(TextureInfo {
        name,
        width,
        height,
        format,
        block_dim,
        block_bytes,
        mips,
    })
}

/// Returns `(block_dimension_px, bytes_per_block)` for Gen9 DXGI texture format byte.
fn format_layout(format: u8, header_stride: u32) -> Option<(u16, usize)> {
    match format {
        // BC1 (DXT1) and BC4 (ATI1): 4x4 blocks, 8 bytes/block.
        0x47 | 0x48 | 0x50 | 0x51 => Some((4, 8)),
        // BC2 (DXT3), BC3 (DXT5), BC5 (ATI2), BC6H, BC7: 4x4 blocks, 16 bytes/block.
        0x4a | 0x4b | 0x4d | 0x4e | 0x53 | 0x54 | 0x5f | 0x60 | 0x62 | 0x63 => Some((4, 16)),
        // Uncompressed 32-bit RGBA/BGRA formats.
        0x1c | 0x1d | 0x57 | 0x5b => Some((1, 4)),
        // Uncompressed 16-bit formats (R16, R8G8, B5G6R5, B5G5R5A1).
        0x31 | 0x38 | 0x55 | 0x56 => Some((1, 2)),
        // Uncompressed 8-bit formats (R8, A8).
        0x3d | 0x41 => Some((1, 1)),
        // Fallback for uncommon uncompressed DXGI formats using Gen9 header stride.
        _ if header_stride > 0 && header_stride <= 16 => Some((1, header_stride as usize)),
        _ => None,
    }
}

fn sys_ptr(sys: &[u8], offset: usize) -> Result<usize, Error> {
    let raw = read_u64_le(sys, offset)?;
    let rel = raw
        .checked_sub(SYS_BASE)
        .ok_or_else(|| Error::Format(format!("无效的 sys 虚拟指针 0x{raw:x}")))?;
    let idx = usize::try_from(rel).map_err(|_| Error::Format("sys 指针溢出".into()))?;
    if idx >= sys.len() {
        return Err(Error::Format(format!(
            "sys 指针偏移 {idx} 超出段长度 {}",
            sys.len()
        )));
    }
    Ok(idx)
}

fn gfx_ptr(sys: &[u8], offset: usize) -> Result<usize, Error> {
    let raw = read_u64_le(sys, offset)?;
    let rel = raw
        .checked_sub(GFX_BASE)
        .ok_or_else(|| Error::Format(format!("无效的 gfx 虚拟指针 0x{raw:x}")))?;
    usize::try_from(rel).map_err(|_| Error::Format("gfx 指针溢出".into()))
}

fn read_cstr_latin1(bytes: &[u8], offset: usize) -> Result<String, Error> {
    let tail = bytes
        .get(offset..)
        .ok_or_else(|| Error::Format(format!("字符串指针 {offset} 越界")))?;
    let Some(nul) = tail.iter().position(|&b| b == 0) else {
        return Err(Error::Format("YTD 纹理名缺少 NUL 终止符".into()));
    };
    Ok(tail[..nul].iter().map(|&b| char::from(b)).collect())
}
