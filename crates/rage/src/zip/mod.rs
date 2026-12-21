//! Streaming ZIP and ZIP64 reader/writer for `.gtakit` packages with strict path safety checks.

mod headers;
mod read;
mod write;

pub use read::ZipReader;
pub use write::ZipWriter;

pub(crate) const LFH_SIG: u32 = 0x0403_4b50;
pub(crate) const DATA_DESC_SIG: u32 = 0x0807_4b50;
pub(crate) const CDH_SIG: u32 = 0x0201_4b50;
pub(crate) const EOCD_SIG: u32 = 0x0605_4b50;
pub(crate) const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;
pub(crate) const ZIP64_LOCATOR_SIG: u32 = 0x0706_4b50;
pub(crate) const ZIP64_EXTRA_ID: u16 = 0x0001;
pub(crate) const FLAG_DATA_DESCRIPTOR: u16 = 0x0008;
pub(crate) const FLAG_UTF8: u16 = 0x0800;
pub(crate) const MAX_U16_SENTINEL: u16 = 0xffff;
pub(crate) const MAX_U32_SENTINEL: u32 = 0xffff_ffff;
pub(crate) const STREAM_BUF_SIZE: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("ZIP 文件 I/O 失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("不是有效的 ZIP/kit 文件：{0}")]
    Format(String),
    #[error("ZIP 条目路径不安全：{0}")]
    UnsafePath(String),
    #[error("ZIP 条目 {name} 使用了不支持的压缩方式：{method}")]
    UnsupportedMethod { name: String, method: u16 },
    #[error(
        "ZIP 条目 {name} 校验失败，文件可能已损坏（期望 CRC32 0x{expected:08x}，实际 0x{actual:08x}）"
    )]
    CrcMismatch {
        name: String,
        expected: u32,
        actual: u32,
    },
    #[error("ZIP 条目 {name} 解压长度不符：期望 {expected}，实际 {actual}")]
    SizeMismatch {
        name: String,
        expected: u64,
        actual: u64,
    },
    #[error("ZIP 中找不到条目：{0}")]
    MissingEntry(String),
}

/// Supported ZIP compression methods (`0 = Stored`, `8 = Deflate`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum CompressionMethod {
    Stored = 0,
    Deflate = 8,
}

impl CompressionMethod {
    pub fn from_u16(name: &str, value: u16) -> Result<Self, Error> {
        match value {
            0 => Ok(Self::Stored),
            8 => Ok(Self::Deflate),
            method => Err(Error::UnsupportedMethod {
                name: name.to_string(),
                method,
            }),
        }
    }
}

/// Central-directory metadata for one ZIP entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZipEntry {
    pub name: String,
    pub method: CompressionMethod,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub data_offset: u64,
}

impl ZipEntry {
    #[must_use]
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

/// Validates a ZIP entry path against traversal, absolute paths, drive letters, and backslashes.
/// Matches Node `on`'s `/^\/|^[a-z]:|(^|\/)\.\.(\/|$)|\\/i` check plus empty/NUL rejection.
pub fn validate_entry_path(name: &str) -> Result<(), Error> {
    if name.is_empty() || name.contains('\0') {
        return Err(Error::UnsafePath(name.to_string()));
    }
    if name.starts_with('/') || name.contains('\\') {
        return Err(Error::UnsafePath(name.to_string()));
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(Error::UnsafePath(name.to_string()));
    }
    if name.split('/').any(|seg| seg == "..") {
        return Err(Error::UnsafePath(name.to_string()));
    }
    Ok(())
}

pub(crate) fn u16_le(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let s = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| Error::Format("读取 ZIP u16 越界".into()))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

pub(crate) fn u32_le(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let s = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Format("读取 ZIP u32 越界".into()))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(crate) fn u64_le(bytes: &[u8], offset: usize) -> Result<u64, Error> {
    let s = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| Error::Format("读取 ZIP u64 越界".into()))?;
    Ok(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}
