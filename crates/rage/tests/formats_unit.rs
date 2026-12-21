#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;

use rage::{
    crypto::joaat,
    gfx::{CompactBuilder, CompactFont, Contour, FontMetrics, Outline, Segment},
    gxt2::{self, Gxt2},
    pso::{self, FLOAT_FIELD_TYPE, Pso},
    rsc::{self, RSC7_MAGIC, Rsc7, Ytd, flags_for_size, segment_size},
    zip::{self, CompressionMethod, ZipReader, ZipWriter, validate_entry_path},
};

fn build_minimal_pso(struct_name: &str, field_name: &str, values: &[f32]) -> Vec<u8> {
    let sh = joaat(struct_name.as_bytes());
    let fh = joaat(field_name.as_bytes());

    let mut psin = Vec::new();
    psin.extend_from_slice(b"PSIN");
    let psin_len = (8 + values.len() * 8) as u32;
    psin.extend_from_slice(&psin_len.to_be_bytes());
    for &v in values {
        psin.extend_from_slice(&v.to_be_bytes());
        psin.extend_from_slice(&42u32.to_be_bytes());
    }

    let mut pmap = Vec::new();
    pmap.extend_from_slice(b"PMAP");
    pmap.extend_from_slice(&32u32.to_be_bytes());
    pmap.extend_from_slice(&1u32.to_be_bytes());
    pmap.extend_from_slice(&1u16.to_be_bytes());
    pmap.extend_from_slice(&0u16.to_be_bytes());
    pmap.extend_from_slice(&sh.to_be_bytes());
    pmap.extend_from_slice(&8u32.to_be_bytes());
    pmap.extend_from_slice(&0u32.to_be_bytes());
    pmap.extend_from_slice(&((values.len() * 8) as u32).to_be_bytes());

    let mut psch = Vec::new();
    psch.extend_from_slice(b"PSCH");
    let def_off = 20u32;
    let psch_len = 20 + 12 + 24;
    psch.extend_from_slice(&(psch_len as u32).to_be_bytes());
    psch.extend_from_slice(&1u32.to_be_bytes());
    psch.extend_from_slice(&sh.to_be_bytes());
    psch.extend_from_slice(&def_off.to_be_bytes());
    // Struct header: 2 members, size = 8.
    psch.extend_from_slice(&2u32.to_be_bytes());
    psch.extend_from_slice(&8u32.to_be_bytes());
    psch.extend_from_slice(&0u32.to_be_bytes());
    // Member 0: float at offset 0.
    psch.extend_from_slice(&fh.to_be_bytes());
    psch.push(FLOAT_FIELD_TYPE);
    psch.push(0);
    psch.extend_from_slice(&0u16.to_be_bytes());
    psch.extend_from_slice(&0u32.to_be_bytes());
    // Member 1: uint32 (type 5) at offset 4.
    psch.extend_from_slice(&joaat(b"count").to_be_bytes());
    psch.push(5);
    psch.push(0);
    psch.extend_from_slice(&4u16.to_be_bytes());
    psch.extend_from_slice(&0u32.to_be_bytes());

    [psin, pmap, psch].concat()
}

#[test]
fn pso_roundtrip_and_error_bounds() {
    let raw = build_minimal_pso("MyStruct", "camShake", &[1.5, 3.0]);
    let mut doc = Pso::parse(&raw).unwrap();
    assert_eq!(doc.as_bytes(), raw.as_slice());
    assert_eq!(
        doc.read_floats("MyStruct", "camShake").unwrap(),
        vec![1.5, 3.0]
    );

    assert_eq!(doc.mul_floats("MyStruct", &[("camShake", 0.5)]).unwrap(), 2);
    assert_eq!(
        doc.read_floats("MyStruct", "camShake").unwrap(),
        vec![0.75, 1.5]
    );

    assert_eq!(doc.set_floats("MyStruct", &[("camShake", 0.0)]).unwrap(), 2);
    assert_eq!(
        doc.read_floats("MyStruct", "camShake").unwrap(),
        vec![0.0, 0.0]
    );

    assert!(matches!(
        doc.set_floats("Missing", &[("camShake", 1.0)]),
        Err(pso::Error::MissingStruct(_))
    ));
    assert!(matches!(
        doc.set_floats("MyStruct", &[("missingField", 1.0)]),
        Err(pso::Error::MissingField { .. })
    ));
    assert!(matches!(
        doc.set_floats("MyStruct", &[("count", 1.0)]),
        Err(pso::Error::NotFloatField { actual: 5, .. })
    ));
    assert!(Pso::parse(&raw[..6]).is_err());
    assert!(Pso::parse(&raw[..raw.len() - 4]).is_err());
}

#[test]
fn gxt2_roundtrip_sorting_and_errors() {
    let mut table = Gxt2::new();
    table.set("Z_KEY", "你好").unwrap();
    table.set("A_KEY", "World").unwrap();
    let encoded = table.to_bytes().unwrap();

    let parsed = Gxt2::parse(&encoded).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed.get_str("a_key"), Some("World"));
    assert_eq!(parsed.get_str("z_key"), Some("你好"));
    // Unmodified round-trip is byte-identical.
    assert_eq!(parsed.to_bytes().unwrap(), encoded);

    // Keys must be stored in ascending unsigned u32 order.
    let hashes: Vec<u32> = parsed.entries().map(|(h, _)| h).collect();
    assert!(hashes.windows(2).all(|w| w[0] < w[1]));

    let mut bad = Gxt2::new();
    assert!(matches!(
        bad.set("BAD", "a\0b"),
        Err(gxt2::Error::EmbeddedNul)
    ));
    assert!(Gxt2::parse(b"NOT_GXT2_HEADER_DATA").is_err());
    assert!(Gxt2::parse(&encoded[..encoded.len() - 1]).is_err());
}

fn build_minimal_ytd(tex_name: &str, width: u16, height: u16) -> Vec<u8> {
    let sys_flags = flags_for_size(0x200, 0).unwrap();
    let gfx_flags = flags_for_size(0x200, 5 << 28).unwrap();
    let mut sys = vec![0u8; segment_size(sys_flags)];
    let mut gfx = vec![0u8; segment_size(gfx_flags)];

    let v_base = 0x5000_0000u64;
    let g_base = 0x6000_0000u64;
    // Texture pointer table at 0x60, 1 texture at 0x80, name at 0x100.
    sys[0x30..0x38].copy_from_slice(&(v_base + 0x60).to_le_bytes());
    sys[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes());
    sys[0x60..0x68].copy_from_slice(&(v_base + 0x80).to_le_bytes());
    sys[0x80 + 0x18..0x80 + 0x1a].copy_from_slice(&width.to_le_bytes());
    sys[0x80 + 0x1a..0x80 + 0x1c].copy_from_slice(&height.to_le_bytes());
    sys[0x80 + 0x1f] = 0x47; // BC1
    sys[0x80 + 0x22] = 2; // 2 mip levels
    sys[0x80 + 0x28..0x80 + 0x30].copy_from_slice(&(v_base + 0x100).to_le_bytes());
    sys[0x80 + 0x38..0x80 + 0x40].copy_from_slice(&(g_base + 16).to_le_bytes());
    sys[0x100..0x100 + tex_name.len()].copy_from_slice(tex_name.as_bytes());

    // Fill 40 bytes (mip 0 = 32 bytes for 8x8 BC1, mip 1 = 8 bytes for 4x4 BC1) at gfx + 16.
    for (i, b) in gfx[16..56].iter_mut().enumerate() {
        *b = (i as u8).wrapping_add(1);
    }

    Rsc7::from_segments(5, sys_flags, gfx_flags, sys, gfx)
        .unwrap()
        .to_bytes()
        .unwrap()
}

#[test]
fn rsc7_and_ytd_roundtrip_and_errors() {
    let raw = build_minimal_ytd("Test_Banner", 8, 8);
    assert_eq!(
        u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]),
        RSC7_MAGIC
    );

    let mut ytd = Ytd::parse(&raw).unwrap();
    // Unmodified round-trip is byte-identical.
    assert_eq!(ytd.to_bytes().unwrap(), raw);
    let tex = ytd.find("test_banner").unwrap();
    assert_eq!(
        (tex.width, tex.height, tex.format, tex.mip_count()),
        (8, 8, 0x47, 2)
    );
    assert_eq!(tex.mips[0].len, 32);
    assert_eq!(tex.mips[1].len, 8);

    // Edit mip 1 and verify length mismatch rejection.
    assert!(matches!(
        ytd.write_mip("test_banner", 1, &[0u8; 7]),
        Err(rsc::Error::MipLengthMismatch {
            expected: 8,
            actual: 7,
            ..
        })
    ));
    ytd.write_mip("test_banner", 1, &[0xaa; 8]).unwrap();
    let repacked = ytd.to_bytes().unwrap();
    let reread = Ytd::parse(&repacked).unwrap();
    assert_eq!(reread.mip_bytes("test_banner", 1).unwrap(), &[0xaa; 8]);
    assert_eq!(reread.mip_bytes("test_banner", 0).unwrap().len(), 32);

    assert!(Rsc7::parse(b"short").is_err());
    assert!(Rsc7::parse(&[0u8; 32]).is_err());
}

#[test]
fn zip_path_safety_crc_and_zip64_roundtrip() {
    for bad in ["", "/abs", "C:drive", "a\\b", "../up", "a/../b", "a/.."] {
        assert!(
            matches!(validate_entry_path(bad), Err(zip::Error::UnsafePath(_))),
            "expected UnsafePath for {bad:?}"
        );
    }
    assert!(validate_entry_path("kit.json").is_ok());
    assert!(validate_entry_path("data/sub/file..name.bin").is_ok());

    for force_zip64 in [false, true] {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.set_force_zip64(force_zip64);
        writer
            .write_entry("kit.json", CompressionMethod::Deflate, br#"{"id":"demo"}"#)
            .unwrap();
        let big = vec![0x5au8; 200_000];
        writer
            .write_entry("data/blob.bin", CompressionMethod::Stored, &big)
            .unwrap();
        let bytes = writer.finish().unwrap().into_inner();

        let mut reader = ZipReader::new(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(reader.entries().len(), 2);
        assert_eq!(reader.read_entry("kit.json").unwrap(), br#"{"id":"demo"}"#);
        assert_eq!(reader.read_entry("data/blob.bin").unwrap(), big);

        // Corrupt 1 payload byte inside stored entry and confirm CRC failure.
        let blob_off = reader.find("data/blob.bin").unwrap().data_offset as usize;
        let mut corrupted = bytes;
        corrupted[blob_off + 10] ^= 0xff;
        let mut bad_reader = ZipReader::new(Cursor::new(corrupted)).unwrap();
        assert!(matches!(
            bad_reader.read_entry("data/blob.bin"),
            Err(zip::Error::CrcMismatch { .. })
        ));
    }

    assert!(ZipReader::new(Cursor::new(b"not a zip".to_vec())).is_err());
}

#[test]
fn visible_spacer_becomes_the_space_glyph() {
    let drawn = Outline::from_contours(vec![Contour {
        start: [0, 0],
        segments: vec![
            Segment::Line([10, 0]),
            Segment::Line([10, 10]),
            Segment::Line([0, 0]),
        ],
    }]);
    let font = CompactBuilder {
        id: 4,
        name: b"Face".to_vec(),
        metrics: FontMetrics {
            flags: 0,
            nominal: 256,
            ascent: 200,
            descent: 56,
            leading: 0,
        },
        glyphs: vec![
            (0x20, 56, Outline::from_contours(Vec::new())),
            (0x41, 90, drawn.clone()),
            (0xb5, 107, drawn),
        ],
        kerning: vec![(0x41, 0xb5, -3)],
    };
    let body = font.encode().unwrap();
    let fixed = CompactFont::parse(&body).unwrap().blank_spacer().unwrap();
    let fixed = CompactFont::parse(&fixed).unwrap();
    let [space, letter, spacer] = fixed.glyphs() else {
        panic!("glyph count changed");
    };
    assert_eq!((spacer.code, spacer.advance), (0xb5, space.advance));
    assert!(fixed.outline(*spacer).unwrap().contours.is_empty());
    assert!(!fixed.outline(*letter).unwrap().contours.is_empty());
    assert_eq!(fixed.kerning().unwrap(), font.kerning);
    assert!(fixed.blank_spacer().is_none());
}
