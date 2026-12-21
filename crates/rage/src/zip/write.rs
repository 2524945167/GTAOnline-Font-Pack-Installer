use std::{
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom, Write},
    path::Path,
};

use crc32fast::Hasher;
use flate2::{Compression, write::DeflateEncoder};

use super::{
    CompressionMethod, Error, FLAG_DATA_DESCRIPTOR, FLAG_UTF8, MAX_U16_SENTINEL, MAX_U32_SENTINEL,
    STREAM_BUF_SIZE, ZipEntry,
    headers::{
        LocalHeaderArgs, WrittenEntry, write_cd_entry, write_eocd, write_local_header,
        write_zip64_data_descriptor, write_zip64_eocd, write_zip64_extra_sizes,
    },
    validate_entry_path,
};

/// Streaming ZIP / ZIP64 writer producing classic ZIP by default (compatible with Node `uf`/`pf`)
/// and upgrading transparently to ZIP64 when limits are exceeded or forced.
pub struct ZipWriter<W> {
    writer: W,
    entries: Vec<WrittenEntry>,
    force_zip64: bool,
    deflate_level: Compression,
}

impl ZipWriter<File> {
    /// Creates a new ZIP / `.gtakit` file on disk.
    pub fn create(path: impl AsRef<Path>) -> Result<Self, Error> {
        Ok(Self::new(File::create(path)?))
    }
}

impl<W: Write + Seek> ZipWriter<W> {
    #[must_use]
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            entries: Vec::new(),
            force_zip64: false,
            deflate_level: Compression::default(),
        }
    }

    /// Forces ZIP64 headers even for small archives (useful for testing ZIP64 interop).
    pub fn set_force_zip64(&mut self, force: bool) {
        self.force_zip64 = force;
    }

    /// Sets the DEFLATE compression level (0–9) for future entries.
    pub fn set_deflate_level(&mut self, level: u32) {
        self.deflate_level = Compression::new(level.min(9));
    }

    /// Writes an in-memory byte slice as a ZIP entry.
    pub fn write_entry(
        &mut self,
        name: &str,
        method: CompressionMethod,
        data: &[u8],
    ) -> Result<ZipEntry, Error> {
        let mut cursor = Cursor::new(data);
        self.write_entry_from_reader(name, method, &mut cursor)
    }

    /// Streams `reader` into a ZIP entry in fixed-size chunks without buffering the full payload.
    pub fn write_entry_from_reader<R: Read>(
        &mut self,
        name: &str,
        method: CompressionMethod,
        reader: &mut R,
    ) -> Result<ZipEntry, Error> {
        validate_entry_path(name)?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| Error::Format(format!("ZIP 条目名过长：{name}")))?;

        let local_offset = self.writer.stream_position()?;
        let pre_zip64 = self.force_zip64 || local_offset >= u64::from(MAX_U32_SENTINEL);
        let init_hdr = LocalHeaderArgs {
            version_needed: if pre_zip64 { 45 } else { 20 },
            flags: FLAG_UTF8,
            method: method as u16,
            crc32: 0,
            csize: 0,
            usize_val: 0,
            name_len,
            extra_len: if pre_zip64 { 20 } else { 0 },
        };
        write_local_header(&mut self.writer, &init_hdr)?;
        self.writer.write_all(name_bytes)?;
        if pre_zip64 {
            write_zip64_extra_sizes(&mut self.writer, 0, 0)?;
        }

        let data_offset = self.writer.stream_position()?;
        let (uncompressed_size, crc32) =
            stream_payload(&mut self.writer, method, reader, self.deflate_level)?;
        let compressed_size = self.writer.stream_position()? - data_offset;
        let (flags, version_needed) = patch_local_header(
            &mut self.writer,
            local_offset,
            pre_zip64,
            method as u16,
            name_bytes,
            crc32,
            compressed_size,
            uncompressed_size,
        )?;

        let entry = ZipEntry {
            name: name.to_string(),
            method,
            crc32,
            compressed_size,
            uncompressed_size,
            local_header_offset: local_offset,
            data_offset,
        };
        self.entries.push(WrittenEntry {
            entry: entry.clone(),
            flags,
            version_needed,
        });
        Ok(entry)
    }

    /// Writes central directory, ZIP64 end records when required, and classic EOCD, then flushes.
    pub fn finish(mut self) -> Result<W, Error> {
        let cd_offset = self.writer.stream_position()?;
        for item in &self.entries {
            write_cd_entry(&mut self.writer, item, self.force_zip64)?;
        }
        let cd_size = self.writer.stream_position()? - cd_offset;
        let count = self.entries.len() as u64;
        let z64 = self.force_zip64
            || count >= u64::from(MAX_U16_SENTINEL)
            || cd_size >= u64::from(MAX_U32_SENTINEL)
            || cd_offset >= u64::from(MAX_U32_SENTINEL);
        if z64 {
            let z64_off = self.writer.stream_position()?;
            write_zip64_eocd(&mut self.writer, count, cd_size, cd_offset, z64_off)?;
        }
        let count16 = if z64 { MAX_U16_SENTINEL } else { count as u16 };
        let cd_size32 = if z64 {
            MAX_U32_SENTINEL
        } else {
            cd_size as u32
        };
        let cd_off32 = if z64 {
            MAX_U32_SENTINEL
        } else {
            cd_offset as u32
        };
        write_eocd(&mut self.writer, count16, cd_size32, cd_off32)?;
        self.writer.flush()?;
        Ok(self.writer)
    }
}

#[allow(clippy::too_many_arguments)]
fn patch_local_header<W: Write + Seek>(
    writer: &mut W,
    local_offset: u64,
    pre_zip64: bool,
    method: u16,
    name_bytes: &[u8],
    crc32: u32,
    csize: u64,
    usize_val: u64,
) -> Result<(u16, u16), Error> {
    let data_end = writer.stream_position()?;
    let name_len = name_bytes.len() as u16;
    let limit = u64::from(MAX_U32_SENTINEL);
    if !pre_zip64 && (usize_val >= limit || csize >= limit) {
        let flags = FLAG_UTF8 | FLAG_DATA_DESCRIPTOR;
        write_zip64_data_descriptor(writer, crc32, csize, usize_val)?;
        let resume = writer.stream_position()?;
        let hdr = LocalHeaderArgs {
            version_needed: 45,
            flags,
            method,
            crc32: 0,
            csize: 0,
            usize_val: 0,
            name_len,
            extra_len: 0,
        };
        writer.seek(SeekFrom::Start(local_offset))?;
        write_local_header(writer, &hdr)?;
        writer.seek(SeekFrom::Start(resume))?;
        return Ok((flags, 45));
    }
    let hdr = LocalHeaderArgs {
        version_needed: if pre_zip64 { 45 } else { 20 },
        flags: FLAG_UTF8,
        method,
        crc32,
        csize: if pre_zip64 {
            MAX_U32_SENTINEL
        } else {
            csize as u32
        },
        usize_val: if pre_zip64 {
            MAX_U32_SENTINEL
        } else {
            usize_val as u32
        },
        name_len,
        extra_len: if pre_zip64 { 20 } else { 0 },
    };
    writer.seek(SeekFrom::Start(local_offset))?;
    write_local_header(writer, &hdr)?;
    if pre_zip64 {
        writer.write_all(name_bytes)?;
        write_zip64_extra_sizes(writer, usize_val, csize)?;
    }
    writer.seek(SeekFrom::Start(data_end))?;
    Ok((FLAG_UTF8, hdr.version_needed))
}

fn stream_payload<W: Write, R: Read>(
    writer: &mut W,
    method: CompressionMethod,
    reader: &mut R,
    deflate_level: Compression,
) -> Result<(u64, u32), Error> {
    let mut buf = vec![0u8; STREAM_BUF_SIZE];
    let mut hasher = Hasher::new();
    let mut total = 0u64;
    match method {
        CompressionMethod::Stored => loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            writer.write_all(&buf[..n])?;
            total += n as u64;
        },
        CompressionMethod::Deflate => {
            let mut encoder = DeflateEncoder::new(writer, deflate_level);
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                encoder.write_all(&buf[..n])?;
                total += n as u64;
            }
            encoder.finish()?;
        }
    }
    Ok((total, hasher.finalize()))
}
