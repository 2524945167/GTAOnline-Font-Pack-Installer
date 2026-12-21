use std::io::Write;

use super::{
    CDH_SIG, DATA_DESC_SIG, EOCD_SIG, Error, LFH_SIG, MAX_U32_SENTINEL, ZIP64_EOCD_SIG,
    ZIP64_EXTRA_ID, ZIP64_LOCATOR_SIG, ZipEntry,
};

pub(super) struct LocalHeaderArgs {
    pub version_needed: u16,
    pub flags: u16,
    pub method: u16,
    pub crc32: u32,
    pub csize: u32,
    pub usize_val: u32,
    pub name_len: u16,
    pub extra_len: u16,
}

pub(super) struct WrittenEntry {
    pub entry: ZipEntry,
    pub flags: u16,
    pub version_needed: u16,
}

pub(super) fn write_local_header<W: Write>(
    writer: &mut W,
    a: &LocalHeaderArgs,
) -> Result<(), Error> {
    let mut hdr = [0u8; 30];
    hdr[0..4].copy_from_slice(&LFH_SIG.to_le_bytes());
    hdr[4..6].copy_from_slice(&a.version_needed.to_le_bytes());
    hdr[6..8].copy_from_slice(&a.flags.to_le_bytes());
    hdr[8..10].copy_from_slice(&a.method.to_le_bytes());
    hdr[14..18].copy_from_slice(&a.crc32.to_le_bytes());
    hdr[18..22].copy_from_slice(&a.csize.to_le_bytes());
    hdr[22..26].copy_from_slice(&a.usize_val.to_le_bytes());
    hdr[26..28].copy_from_slice(&a.name_len.to_le_bytes());
    hdr[28..30].copy_from_slice(&a.extra_len.to_le_bytes());
    writer.write_all(&hdr)?;
    Ok(())
}

pub(super) fn write_zip64_extra_sizes<W: Write>(
    writer: &mut W,
    usize_val: u64,
    csize: u64,
) -> Result<(), Error> {
    let mut buf = [0u8; 20];
    buf[0..2].copy_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
    buf[2..4].copy_from_slice(&16u16.to_le_bytes());
    buf[4..12].copy_from_slice(&usize_val.to_le_bytes());
    buf[12..20].copy_from_slice(&csize.to_le_bytes());
    writer.write_all(&buf)?;
    Ok(())
}

pub(super) fn write_zip64_data_descriptor<W: Write>(
    writer: &mut W,
    crc32: u32,
    csize: u64,
    usize_val: u64,
) -> Result<(), Error> {
    let mut buf = [0u8; 24];
    buf[0..4].copy_from_slice(&DATA_DESC_SIG.to_le_bytes());
    buf[4..8].copy_from_slice(&crc32.to_le_bytes());
    buf[8..16].copy_from_slice(&csize.to_le_bytes());
    buf[16..24].copy_from_slice(&usize_val.to_le_bytes());
    writer.write_all(&buf)?;
    Ok(())
}

fn build_cd_zip64_extra(e: &ZipEntry, force: bool) -> (Vec<u8>, u32, u32, u32) {
    let need_u = force || e.uncompressed_size >= u64::from(MAX_U32_SENTINEL);
    let need_c = force || e.compressed_size >= u64::from(MAX_U32_SENTINEL);
    let need_o = force || e.local_header_offset >= u64::from(MAX_U32_SENTINEL);
    let mut extra = Vec::new();
    if need_u || need_c || need_o {
        let mut body = Vec::with_capacity(24);
        if need_u {
            body.extend_from_slice(&e.uncompressed_size.to_le_bytes());
        }
        if need_c {
            body.extend_from_slice(&e.compressed_size.to_le_bytes());
        }
        if need_o {
            body.extend_from_slice(&e.local_header_offset.to_le_bytes());
        }
        extra.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
        extra.extend_from_slice(&(body.len() as u16).to_le_bytes());
        extra.extend_from_slice(&body);
    }
    let u32_val = if need_u {
        MAX_U32_SENTINEL
    } else {
        e.uncompressed_size as u32
    };
    let c32_val = if need_c {
        MAX_U32_SENTINEL
    } else {
        e.compressed_size as u32
    };
    let o32_val = if need_o {
        MAX_U32_SENTINEL
    } else {
        e.local_header_offset as u32
    };
    (extra, u32_val, c32_val, o32_val)
}

pub(super) fn write_cd_entry<W: Write>(
    writer: &mut W,
    item: &WrittenEntry,
    force_zip64: bool,
) -> Result<(), Error> {
    let e = &item.entry;
    let (extra, u32_val, c32_val, o32_val) = build_cd_zip64_extra(e, force_zip64);
    let ver = if extra.is_empty() {
        item.version_needed
    } else {
        45
    };
    let mut cd = [0u8; 46];
    cd[0..4].copy_from_slice(&CDH_SIG.to_le_bytes());
    cd[4..6].copy_from_slice(&ver.to_le_bytes());
    cd[6..8].copy_from_slice(&ver.to_le_bytes());
    cd[8..10].copy_from_slice(&item.flags.to_le_bytes());
    cd[10..12].copy_from_slice(&(e.method as u16).to_le_bytes());
    cd[16..20].copy_from_slice(&e.crc32.to_le_bytes());
    cd[20..24].copy_from_slice(&c32_val.to_le_bytes());
    cd[24..28].copy_from_slice(&u32_val.to_le_bytes());
    cd[28..30].copy_from_slice(&(e.name.len() as u16).to_le_bytes());
    cd[30..32].copy_from_slice(&(extra.len() as u16).to_le_bytes());
    cd[42..46].copy_from_slice(&o32_val.to_le_bytes());
    writer.write_all(&cd)?;
    writer.write_all(e.name.as_bytes())?;
    writer.write_all(&extra)?;
    Ok(())
}

pub(super) fn write_zip64_eocd<W: Write>(
    writer: &mut W,
    count: u64,
    cd_size: u64,
    cd_offset: u64,
    z64_off: u64,
) -> Result<(), Error> {
    let mut rec = [0u8; 56];
    rec[0..4].copy_from_slice(&ZIP64_EOCD_SIG.to_le_bytes());
    rec[4..12].copy_from_slice(&44u64.to_le_bytes());
    rec[12..14].copy_from_slice(&45u16.to_le_bytes());
    rec[14..16].copy_from_slice(&45u16.to_le_bytes());
    rec[24..32].copy_from_slice(&count.to_le_bytes());
    rec[32..40].copy_from_slice(&count.to_le_bytes());
    rec[40..48].copy_from_slice(&cd_size.to_le_bytes());
    rec[48..56].copy_from_slice(&cd_offset.to_le_bytes());
    writer.write_all(&rec)?;

    let mut loc = [0u8; 20];
    loc[0..4].copy_from_slice(&ZIP64_LOCATOR_SIG.to_le_bytes());
    loc[8..16].copy_from_slice(&z64_off.to_le_bytes());
    loc[16..20].copy_from_slice(&1u32.to_le_bytes());
    writer.write_all(&loc)?;
    Ok(())
}

pub(super) fn write_eocd<W: Write>(
    writer: &mut W,
    count: u16,
    cd_size: u32,
    cd_offset: u32,
) -> Result<(), Error> {
    let mut eocd = [0u8; 22];
    eocd[0..4].copy_from_slice(&EOCD_SIG.to_le_bytes());
    eocd[8..10].copy_from_slice(&count.to_le_bytes());
    eocd[10..12].copy_from_slice(&count.to_le_bytes());
    eocd[12..16].copy_from_slice(&cd_size.to_le_bytes());
    eocd[16..20].copy_from_slice(&cd_offset.to_le_bytes());
    writer.write_all(&eocd)?;
    Ok(())
}
