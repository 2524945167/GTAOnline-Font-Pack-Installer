use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::FontError;

/// Minimum allowed font file size (SFNT offset table header).
pub const MIN_FONT_BYTES: usize = 12;

/// Maximum allowed font file size (32 MiB, matching Node `maxFontBytes`).
pub const MAX_FONT_BYTES: usize = 32 * 1024 * 1024;

const FORBIDDEN_TABLES: &[[u8; 4]] = &[
    *b"fvar", *b"gvar", *b"CFF2", *b"COLR", *b"SVG ", *b"CBDT", *b"sbix", *b"EBDT",
];

const REQUIRED_TABLES: &[([u8; 4], usize)] = &[
    (*b"OS/2", 10),
    (*b"head", 54),
    (*b"maxp", 6),
    (*b"cmap", 4),
    (*b"hhea", 36),
    (*b"hmtx", 4),
];

/// Supported static font container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontType {
    Ttf,
    Otf,
}

impl FontType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ttf => "ttf",
            Self::Otf => "otf",
        }
    }
}

/// Low-level SFNT inspection result matching Node `inspectFont`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontInspection {
    #[serde(rename = "type")]
    pub font_type: FontType,
    #[serde(rename = "fsType")]
    pub fs_type: u16,
    pub units_per_em: u16,
    pub glyphs: u16,
    #[serde(rename = "fontId")]
    pub font_id: String,
    pub(crate) win_ascent: Option<u16>,
    pub(crate) win_descent: Option<u16>,
}

/// Validates raw TTF/OTF bytes against SFNT structure, feature, and embedding rules (`inspectFont`).
pub fn inspect_font(bytes: &[u8]) -> Result<FontInspection, FontError> {
    if bytes.len() < MIN_FONT_BYTES || bytes.len() > MAX_FONT_BYTES {
        return Err(FontError::InvalidFileSize);
    }

    let magic = read_u32_be(bytes, 0);
    let font_type = match magic {
        0x4F54_544F => FontType::Otf,
        0x0001_0000 | 0x7472_7565 => FontType::Ttf,
        _ => return Err(FontError::UnsupportedFontFormat),
    };

    let tables = parse_table_directory(bytes)?;
    validate_required_tables(&tables, font_type)?;

    let head = tables
        .get(b"head")
        .ok_or_else(|| FontError::MissingOrTruncatedTable("head".into()))?;
    let maxp = tables
        .get(b"maxp")
        .ok_or_else(|| FontError::MissingOrTruncatedTable("maxp".into()))?;
    let os2 = tables
        .get(b"OS/2")
        .ok_or_else(|| FontError::MissingOrTruncatedTable("OS/2".into()))?;

    let units_per_em = read_u16_be(head, 18);
    let glyphs = read_u16_be(maxp, 4);
    if !(16..=16384).contains(&units_per_em) || glyphs == 0 {
        return Err(FontError::InvalidUnitsOrGlyphCount);
    }

    // fsType is recorded but not enforced: players import fonts for their own game, and honoring
    // the font's license is up to them.
    let fs_type = read_u16_be(os2, 8);

    let (win_ascent, win_descent) = if os2.len() >= 78 {
        (Some(read_u16_be(os2, 74)), Some(read_u16_be(os2, 76)))
    } else {
        (None, None)
    };

    Ok(FontInspection {
        font_type,
        fs_type,
        units_per_em,
        glyphs,
        font_id: format!("sha256:{}", sha256_hex(bytes)),
        win_ascent,
        win_descent,
    })
}

fn validate_required_tables(
    tables: &BTreeMap<[u8; 4], &[u8]>,
    font_type: FontType,
) -> Result<(), FontError> {
    for tag in FORBIDDEN_TABLES {
        if tables.contains_key(tag) {
            return Err(FontError::UnsupportedFontFeatures);
        }
    }
    for &(tag, min_len) in REQUIRED_TABLES {
        let len = tables.get(&tag).map_or(0, |slice| slice.len());
        if len < min_len {
            return Err(FontError::MissingOrTruncatedTable(tag_to_string(tag)));
        }
    }
    let has_outlines = match font_type {
        FontType::Otf => tables.get(b"CFF ").is_some_and(|t| !t.is_empty()),
        FontType::Ttf => {
            tables.get(b"glyf").is_some_and(|t| !t.is_empty())
                && tables.get(b"loca").is_some_and(|t| !t.is_empty())
        }
    };
    if !has_outlines {
        return Err(FontError::MissingOutlineTables);
    }
    Ok(())
}

fn parse_table_directory(bytes: &[u8]) -> Result<BTreeMap<[u8; 4], &[u8]>, FontError> {
    let count = usize::from(read_u16_be(bytes, 4));
    let dir_end = 12usize
        .checked_add(count.saturating_mul(16))
        .ok_or(FontError::InvalidSfntDirectory)?;
    if !(1..=128).contains(&count) || dir_end > bytes.len() {
        return Err(FontError::InvalidSfntDirectory);
    }

    let mut tables = BTreeMap::new();
    for i in 0..count {
        let off = 12 + i * 16;
        let tag: [u8; 4] = [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]];
        let start = read_u32_be(bytes, off + 8) as usize;
        let length = read_u32_be(bytes, off + 12) as usize;
        let end = start.checked_add(length);
        if tables.contains_key(&tag) || start < dir_end || end.is_none_or(|e| e > bytes.len()) {
            return Err(FontError::InvalidSfntTable(tag_to_string(tag)));
        }
        tables.insert(tag, &bytes[start..start + length]);
    }
    Ok(tables)
}

fn read_u16_be(bytes: &[u8], off: usize) -> u16 {
    u16::from_be_bytes([bytes[off], bytes[off + 1]])
}

fn read_u32_be(bytes: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn tag_to_string(tag: [u8; 4]) -> String {
    tag.iter().map(|&b| char::from(b)).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for &b in &digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
