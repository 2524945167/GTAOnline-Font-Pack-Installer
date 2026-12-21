#![allow(clippy::unwrap_used, clippy::expect_used)]

use fontkit::{
    BBox, Contour, FontError, FontScaleConfig, FontType, GlyphOutline, GlyphTransform,
    MAX_OUTLINE_COORD, MAX_OUTLINE_POINTS, Point, Segment, compute_bbox, contours_to_svg_path,
    inspect_font, is_blank_allowed, is_cjk_code, is_latin_code, missing_required_chars,
    transform_outline, validate_outline_limits,
};

/// Builds a minimal synthetic SFNT binary from `(tag, payload)` tables for validation tests.
fn build_sfnt(magic: u32, tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let dir_end = 12 + tables.len() * 16;
    let mut out = Vec::with_capacity(dir_end + 512);
    out.extend_from_slice(&magic.to_be_bytes());
    out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0u8; 6]);

    let mut offset = dir_end;
    let mut body = Vec::new();
    for (tag, data) in tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        offset += data.len();
    }
    out.extend_from_slice(&body);
    out
}

fn minimal_valid_tables(em: u16, glyphs: u16, fs_type: u16, otf: bool) -> Vec<([u8; 4], Vec<u8>)> {
    let mut head = vec![0u8; 54];
    head[18..20].copy_from_slice(&em.to_be_bytes());
    let mut maxp = vec![0u8; 6];
    maxp[4..6].copy_from_slice(&glyphs.to_be_bytes());
    let mut os2 = vec![0u8; 78];
    os2[8..10].copy_from_slice(&fs_type.to_be_bytes());

    let mut tables = vec![
        (*b"OS/2", os2),
        (*b"head", head),
        (*b"maxp", maxp),
        (*b"cmap", vec![0u8; 8]),
        (*b"hhea", vec![0u8; 36]),
        (*b"hmtx", vec![0u8; 4]),
    ];
    if otf {
        tables.push((*b"CFF ", vec![1u8; 16]));
    } else {
        tables.push((*b"glyf", vec![1u8; 16]));
        tables.push((*b"loca", vec![0u8; 8]));
    }
    tables
}

#[test]
fn inspect_accepts_minimal_ttf_and_otf_and_rejects_bad_size_or_magic() {
    let ttf = build_sfnt(0x0001_0000, &minimal_valid_tables(1000, 10, 0, false));
    let info = inspect_font(&ttf).unwrap();
    assert_eq!(info.font_type, FontType::Ttf);
    assert_eq!(info.fs_type, 0);
    assert_eq!(info.glyphs, 10);
    assert!(info.font_id.starts_with("sha256:"));

    let otf = build_sfnt(0x4F54_544F, &minimal_valid_tables(1000, 20, 8, true));
    let otf_info = inspect_font(&otf).unwrap();
    assert_eq!(otf_info.font_type, FontType::Otf);
    assert_eq!(otf_info.fs_type, 8);

    assert!(matches!(
        inspect_font(&[0u8; 11]),
        Err(FontError::InvalidFileSize)
    ));
    // Font collection (`ttcf`) and WOFF2 (`wOF2`) must be rejected.
    let ttcf = build_sfnt(
        u32::from_be_bytes(*b"ttcf"),
        &minimal_valid_tables(1000, 5, 0, false),
    );
    assert!(matches!(
        inspect_font(&ttcf),
        Err(FontError::UnsupportedFontFormat)
    ));
    let woff2 = build_sfnt(
        u32::from_be_bytes(*b"wOF2"),
        &minimal_valid_tables(1000, 5, 0, false),
    );
    assert!(matches!(
        inspect_font(&woff2),
        Err(FontError::UnsupportedFontFormat)
    ));
}

#[test]
fn inspect_rejects_directory_corruption_and_forbidden_tables() {
    // Forbidden variable/color/bitmap tables.
    for forbidden in [
        b"fvar", b"gvar", b"CFF2", b"COLR", b"SVG ", b"CBDT", b"sbix", b"EBDT",
    ] {
        let mut tables = minimal_valid_tables(1000, 10, 0, false);
        tables.push((*forbidden, vec![1u8; 8]));
        let bytes = build_sfnt(0x0001_0000, &tables);
        assert!(matches!(
            inspect_font(&bytes),
            Err(FontError::UnsupportedFontFeatures)
        ));
    }

    // Embedding restrictions in OS/2 fsType are reported, not rejected.
    let restricted = build_sfnt(0x0001_0000, &minimal_valid_tables(1000, 10, 4, false));
    assert_eq!(inspect_font(&restricted).unwrap().fs_type, 4);

    // Invalid unitsPerEm or zero numGlyphs.
    let bad_em = build_sfnt(0x0001_0000, &minimal_valid_tables(8, 10, 0, false));
    assert!(matches!(
        inspect_font(&bad_em),
        Err(FontError::InvalidUnitsOrGlyphCount)
    ));
    let zero_glyphs = build_sfnt(0x0001_0000, &minimal_valid_tables(1000, 0, 0, false));
    assert!(matches!(
        inspect_font(&zero_glyphs),
        Err(FontError::InvalidUnitsOrGlyphCount)
    ));

    // Duplicate table tag.
    let mut dup = minimal_valid_tables(1000, 10, 0, false);
    dup.push((*b"cmap", vec![0u8; 8]));
    assert!(matches!(
        inspect_font(&build_sfnt(0x0001_0000, &dup)),
        Err(FontError::InvalidSfntTable(_))
    ));

    // Missing outline table (OTF without CFF).
    let mut no_cff = minimal_valid_tables(1000, 10, 0, true);
    no_cff.retain(|(tag, _)| tag != b"CFF ");
    assert!(matches!(
        inspect_font(&build_sfnt(0x4F54_544F, &no_cff)),
        Err(FontError::MissingOutlineTables)
    ));
}

#[test]
fn outline_limits_and_svg_formatting() {
    let ok = vec![Contour {
        start: Point { x: 0, y: 0 },
        segments: vec![
            Segment::Line(Point { x: 100, y: 0 }),
            Segment::Quad {
                ctrl: Point { x: 100, y: 50 },
                end: Point { x: 0, y: 100 },
            },
        ],
    }];
    validate_outline_limits(&ok).unwrap();
    assert_eq!(
        compute_bbox(&ok),
        Some(BBox {
            min_x: 0,
            min_y: 0,
            max_x: 100,
            max_y: 100,
        })
    );
    assert_eq!(contours_to_svg_path(&ok), "M0 0L100 0Q100 50 0 100Z");

    let too_far = vec![Contour {
        start: Point {
            x: MAX_OUTLINE_COORD + 1,
            y: 0,
        },
        segments: vec![Segment::Line(Point { x: 10, y: 10 })],
    }];
    assert!(matches!(
        validate_outline_limits(&too_far),
        Err(FontError::OutlineCoordinateLimit)
    ));

    let too_many = vec![Contour {
        start: Point { x: 0, y: 0 },
        segments: vec![Segment::Line(Point { x: 1, y: 1 }); MAX_OUTLINE_POINTS],
    }];
    assert!(matches!(
        validate_outline_limits(&too_many),
        Err(FontError::OutlineComplexityLimit)
    ));
}

#[test]
fn codepoint_scaling_and_coverage_helpers() {
    let scaling = FontScaleConfig::new(85, 115).unwrap();
    assert!(FontScaleConfig::new(87, 100).is_err());
    assert!(is_cjk_code('汉' as u32));
    assert!(is_latin_code('A' as u32));
    assert!((scaling.ratio_for_code('汉' as u32) - 0.85).abs() < 1e-9);
    assert!((scaling.ratio_for_code('A' as u32) - 1.15).abs() < 1e-9);
    assert!((scaling.ratio_for_code('★' as u32) - 1.0).abs() < 1e-9);

    let contours = vec![Contour {
        start: Point { x: 0, y: 0 },
        segments: vec![Segment::Line(Point { x: 100, y: -100 })],
    }];
    let outline = GlyphOutline {
        advance: 200,
        bbox: compute_bbox(&contours),
        contours,
    };
    let scaled = transform_outline(
        &outline,
        GlyphTransform {
            units: 1.0,
            scale: 0.85,
            pivot: GlyphTransform::pivot_for_ascent(220),
        },
    );
    assert_eq!(scaled.advance, 170);
    assert!(is_blank_allowed(' '));
    assert_eq!(
        missing_required_chars("ABA".chars(), |c| c == 'A'),
        vec!['B']
    );
}
