use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

use crc32fast::Hasher;
use flate2::read::DeflateDecoder;

use super::{
    CDH_SIG, CompressionMethod, EOCD_SIG, Error, LFH_SIG, MAX_U16_SENTINEL, MAX_U32_SENTINEL,
    STREAM_BUF_SIZE, ZIP64_EOCD_SIG, ZIP64_EXTRA_ID, ZIP64_LOCATOR_SIG, ZipEntry, u16_le, u32_le,
    u64_le, validate_entry_path,
};

const MAX_EOCD_SCAN: u64 = 65_558;

struct CentralDirSpan {
    entry_count: u64,
    cd_size: u64,
    cd_offset: u64,
}

/// Streaming ZIP / ZIP64 reader. Reads only metadata on open and streams entry bodies in chunks.
pub struct ZipReader<R> {
    reader: R,
    entries: Vec<ZipEntry>,
}

impl ZipReader<File> {
    /// Opens a ZIP / `.gtakit` file on disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let file = File::open(path)?;
        Self::new(file)
    }
}

impl<R: Read + Seek> ZipReader<R> {
    /// Parses the EOCD (and ZIP64 EOCD if present) and central directory from `reader`.
    pub fn new(mut reader: R) -> Result<Self, Error> {
        let file_len = reader.seek(SeekFrom::End(0))?;
        let span = locate_central_directory(&mut reader, file_len)?;
        let entries = parse_central_directory(&mut reader, &span, file_len)?;
        Ok(Self { reader, entries })
    }

    #[must_use]
    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    #[must_use]
    pub fn find(&self, name: &str) -> Option<&ZipEntry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// Reads a whole entry into memory with CRC32 verification (best for small files like `kit.json`).
    pub fn read_entry(&mut self, name: &str) -> Result<Vec<u8>, Error> {
        let entry = self
            .find(name)
            .ok_or_else(|| Error::MissingEntry(name.to_string()))?
            .clone();
        let cap = usize::try_from(entry.uncompressed_size).unwrap_or(0);
        let mut out = Vec::with_capacity(cap.min(16 * 1024 * 1024));
        self.extract_to(&entry, &mut out)?;
        Ok(out)
    }

    /// Streams and verifies an entry into `writer` in fixed-size chunks without buffering the full file.
    pub fn extract_to<W: Write>(&mut self, entry: &ZipEntry, writer: &mut W) -> Result<u64, Error> {
        self.extract_to_with_progress(entry, writer, |_| {})
    }

    /// Streams and verifies an entry into `writer`, calling `on_chunk(bytes_written_delta)` per chunk.
    pub fn extract_to_with_progress<W: Write, F: FnMut(u64)>(
        &mut self,
        entry: &ZipEntry,
        writer: &mut W,
        mut on_chunk: F,
    ) -> Result<u64, Error> {
        self.reader.seek(SeekFrom::Start(entry.data_offset))?;
        let mut limited = (&mut self.reader).take(entry.compressed_size);
        let (written, actual_crc) = match entry.method {
            CompressionMethod::Stored => copy_with_crc(&mut limited, writer, &mut on_chunk)?,
            CompressionMethod::Deflate => {
                let mut decoder = DeflateDecoder::new(&mut limited);
                copy_with_crc(&mut decoder, writer, &mut on_chunk)?
            }
        };
        if written != entry.uncompressed_size {
            return Err(Error::SizeMismatch {
                name: entry.name.clone(),
                expected: entry.uncompressed_size,
                actual: written,
            });
        }
        if actual_crc != entry.crc32 {
            return Err(Error::CrcMismatch {
                name: entry.name.clone(),
                expected: entry.crc32,
                actual: actual_crc,
            });
        }
        Ok(written)
    }
}

fn copy_with_crc<R: Read, W: Write, F: FnMut(u64)>(
    reader: &mut R,
    writer: &mut W,
    on_chunk: &mut F,
) -> Result<(u64, u32), Error> {
    let mut buf = vec![0u8; STREAM_BUF_SIZE];
    let mut hasher = Hasher::new();
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        hasher.update(chunk);
        writer.write_all(chunk)?;
        total += n as u64;
        on_chunk(n as u64);
    }
    Ok((total, hasher.finalize()))
}

fn locate_central_directory<R: Read + Seek>(
    reader: &mut R,
    file_len: u64,
) -> Result<CentralDirSpan, Error> {
    if file_len < 22 {
        return Err(Error::Format("找不到 ZIP 目录（文件过小）".into()));
    }
    let scan_len = file_len.min(MAX_EOCD_SCAN) as usize;
    let scan_start = file_len - scan_len as u64;
    reader.seek(SeekFrom::Start(scan_start))?;
    let mut tail = vec![0u8; scan_len];
    reader.read_exact(&mut tail)?;

    let eocd_rel = find_eocd(&tail).ok_or_else(|| Error::Format("找不到 ZIP 目录".into()))?;
    let eocd_abs = scan_start + eocd_rel as u64;
    let count16 = u16_le(&tail, eocd_rel + 10)?;
    let cd_size32 = u32_le(&tail, eocd_rel + 12)?;
    let cd_off32 = u32_le(&tail, eocd_rel + 16)?;

    let needs_zip64 = count16 == MAX_U16_SENTINEL
        || cd_size32 == MAX_U32_SENTINEL
        || cd_off32 == MAX_U32_SENTINEL;
    if let Some(span) = try_read_zip64_eocd(reader, eocd_abs, file_len)? {
        return Ok(span);
    }
    if needs_zip64 {
        return Err(Error::Format("ZIP64 定位块缺失或损坏".into()));
    }
    Ok(CentralDirSpan {
        entry_count: u64::from(count16),
        cd_size: u64::from(cd_size32),
        cd_offset: u64::from(cd_off32),
    })
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
    if tail.len() < 22 {
        return None;
    }
    let mut pos = tail.len() - 22;
    loop {
        if u32::from_le_bytes([tail[pos], tail[pos + 1], tail[pos + 2], tail[pos + 3]]) == EOCD_SIG
        {
            let comment_len = usize::from(u16::from_le_bytes([tail[pos + 20], tail[pos + 21]]));
            if pos + 22 + comment_len == tail.len() {
                return Some(pos);
            }
        }
        if pos == 0 {
            return None;
        }
        pos -= 1;
    }
}

fn try_read_zip64_eocd<R: Read + Seek>(
    reader: &mut R,
    eocd_abs: u64,
    file_len: u64,
) -> Result<Option<CentralDirSpan>, Error> {
    if eocd_abs < 20 {
        return Ok(None);
    }
    reader.seek(SeekFrom::Start(eocd_abs - 20))?;
    let mut loc = [0u8; 20];
    reader.read_exact(&mut loc)?;
    if u32_le(&loc, 0)? != ZIP64_LOCATOR_SIG {
        return Ok(None);
    }
    let z64_off = u64_le(&loc, 8)?;
    if z64_off.checked_add(56).is_none_or(|end| end > file_len) {
        return Err(Error::Format("ZIP64 目录结束记录越界".into()));
    }
    reader.seek(SeekFrom::Start(z64_off))?;
    let mut rec = [0u8; 56];
    reader.read_exact(&mut rec)?;
    if u32_le(&rec, 0)? != ZIP64_EOCD_SIG || u64_le(&rec, 4)? < 44 {
        return Err(Error::Format("ZIP64 目录结束记录签名或长度无效".into()));
    }
    Ok(Some(CentralDirSpan {
        entry_count: u64_le(&rec, 32)?,
        cd_size: u64_le(&rec, 40)?,
        cd_offset: u64_le(&rec, 48)?,
    }))
}

fn parse_central_directory<R: Read + Seek>(
    reader: &mut R,
    span: &CentralDirSpan,
    file_len: u64,
) -> Result<Vec<ZipEntry>, Error> {
    let cd_end = span
        .cd_offset
        .checked_add(span.cd_size)
        .ok_or_else(|| Error::Format("中央目录偏移溢出".into()))?;
    if cd_end > file_len {
        return Err(Error::Format("中央目录超出文件边界".into()));
    }
    let cd_len = usize::try_from(span.cd_size).map_err(|_| Error::Format("中央目录过大".into()))?;
    reader.seek(SeekFrom::Start(span.cd_offset))?;
    let mut cd = vec![0u8; cd_len];
    reader.read_exact(&mut cd)?;

    let count =
        usize::try_from(span.entry_count).map_err(|_| Error::Format("条目数量过大".into()))?;
    let mut entries = Vec::with_capacity(count.min(65_536));
    let mut pos = 0usize;
    for _ in 0..count {
        let (entry, next_pos) = parse_cd_entry(&cd, pos, reader, file_len)?;
        entries.push(entry);
        pos = next_pos;
    }
    Ok(entries)
}

fn parse_cd_entry<R: Read + Seek>(
    cd: &[u8],
    pos: usize,
    reader: &mut R,
    file_len: u64,
) -> Result<(ZipEntry, usize), Error> {
    if pos + 46 > cd.len() || u32_le(cd, pos)? != CDH_SIG {
        return Err(Error::Format("ZIP 中央目录条目损坏".into()));
    }
    let method_raw = u16_le(cd, pos + 10)?;
    let crc32 = u32_le(cd, pos + 16)?;
    let csize32 = u32_le(cd, pos + 20)?;
    let usize32 = u32_le(cd, pos + 24)?;
    let name_len = usize::from(u16_le(cd, pos + 28)?);
    let extra_len = usize::from(u16_le(cd, pos + 30)?);
    let comment_len = usize::from(u16_le(cd, pos + 32)?);
    let lfh_off32 = u32_le(cd, pos + 42)?;

    let name_start = pos + 46;
    let extra_start = name_start + name_len;
    let next_pos = extra_start + extra_len + comment_len;
    if next_pos > cd.len() {
        return Err(Error::Format("ZIP 中央目录条目超出目录边界".into()));
    }
    let name = String::from_utf8(cd[name_start..extra_start].to_vec())
        .map_err(|_| Error::Format("ZIP 条目名称不是有效 UTF-8".into()))?;
    validate_entry_path(&name)?;
    let method = CompressionMethod::from_u16(&name, method_raw)?;

    let (uncompressed_size, compressed_size, local_header_offset) = resolve_zip64_extra(
        &cd[extra_start..extra_start + extra_len],
        usize32,
        csize32,
        lfh_off32,
    )?;

    let data_offset =
        resolve_local_data_offset(reader, local_header_offset, compressed_size, file_len)?;
    Ok((
        ZipEntry {
            name,
            method,
            crc32,
            compressed_size,
            uncompressed_size,
            local_header_offset,
            data_offset,
        },
        next_pos,
    ))
}

fn resolve_zip64_extra(
    extra: &[u8],
    usize32: u32,
    csize32: u32,
    lfh_off32: u32,
) -> Result<(u64, u64, u64), Error> {
    let need_u = usize32 == MAX_U32_SENTINEL;
    let need_c = csize32 == MAX_U32_SENTINEL;
    let need_o = lfh_off32 == MAX_U32_SENTINEL;
    if !need_u && !need_c && !need_o {
        return Ok((u64::from(usize32), u64::from(csize32), u64::from(lfh_off32)));
    }
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let id = u16_le(extra, pos)?;
        let len = usize::from(u16_le(extra, pos + 2)?);
        let body = extra
            .get(pos + 4..pos + 4 + len)
            .ok_or_else(|| Error::Format("ZIP 扩展字段越界".into()))?;
        if id == ZIP64_EXTRA_ID {
            let mut cur = 0usize;
            let u = if need_u {
                let v = u64_le(body, cur)?;
                cur += 8;
                v
            } else {
                u64::from(usize32)
            };
            let c = if need_c {
                let v = u64_le(body, cur)?;
                cur += 8;
                v
            } else {
                u64::from(csize32)
            };
            let o = if need_o {
                u64_le(body, cur)?
            } else {
                u64::from(lfh_off32)
            };
            return Ok((u, c, o));
        }
        pos += 4 + len;
    }
    Err(Error::Format("缺少 ZIP64 扩展信息块".into()))
}

fn resolve_local_data_offset<R: Read + Seek>(
    reader: &mut R,
    local_header_offset: u64,
    compressed_size: u64,
    file_len: u64,
) -> Result<u64, Error> {
    if local_header_offset
        .checked_add(30)
        .is_none_or(|end| end > file_len)
    {
        return Err(Error::Format("本地文件头偏移越界".into()));
    }
    reader.seek(SeekFrom::Start(local_header_offset))?;
    let mut lfh = [0u8; 30];
    reader.read_exact(&mut lfh)?;
    if u32_le(&lfh, 0)? != LFH_SIG {
        return Err(Error::Format("本地文件头签名无效".into()));
    }
    let name_len = u64::from(u16_le(&lfh, 26)?);
    let extra_len = u64::from(u16_le(&lfh, 28)?);
    let data_offset = local_header_offset
        .checked_add(30)
        .and_then(|v| v.checked_add(name_len))
        .and_then(|v| v.checked_add(extra_len))
        .ok_or_else(|| Error::Format("数据起始偏移溢出".into()))?;
    if data_offset
        .checked_add(compressed_size)
        .is_none_or(|end| end > file_len)
    {
        return Err(Error::Format("条目压缩数据超出文件边界".into()));
    }
    Ok(data_offset)
}
