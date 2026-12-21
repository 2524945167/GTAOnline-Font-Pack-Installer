use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use ttf_parser::{Face, GlyphId, name_id};

use crate::{
    coverage::{CoverageRow, compute_platform_coverage, is_blank_allowed, missing_required_chars},
    error::FontError,
    glyph::{
        FontScaleConfig, GlyphPreviewResponse, GlyphTransform, contours_to_svg_path,
        transform_outline,
    },
    inspect::{FontInspection, FontType, inspect_font},
    outline::{GlyphOutline, extract_glyph_outline, js_round},
};

/// Default nominal EM units matching `tools/ttf.mjs`.
pub const DEFAULT_NOMINAL: u16 = 256;

/// High-level metadata returned after inspecting and loading a font (`inspectFont` + `importFont`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontMetadata {
    #[serde(rename = "fontId")]
    pub font_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub font_type: FontType,
    #[serde(rename = "fsType")]
    pub fs_type: u16,
    pub units_per_em: u16,
    pub glyphs: u16,
    #[serde(rename = "bmpGlyphs")]
    pub bmp_glyphs: usize,
    pub nominal: u16,
    pub asc: i32,
    pub desc: i32,
    pub lead: i32,
}

type CacheKey = ((u64, u64, i32), u16);

/// Character paired with its optional cached outline from a batch query.
pub type CharOutline = (char, Option<Arc<GlyphOutline>>);

/// Loaded and validated static TTF/OTF font with in-process per-(transform, glyph) outline caching.
pub struct FontFace {
    bytes: Arc<[u8]>,
    metadata: FontMetadata,
    bmp_map: BTreeMap<u16, u16>,
    outline_cache: Mutex<HashMap<CacheKey, Arc<GlyphOutline>>>,
}

impl FontFace {
    /// Parses, validates, and indexes a font from raw bytes using `DEFAULT_NOMINAL` (256).
    pub fn from_bytes(bytes: Vec<u8>, fallback_name: Option<&str>) -> Result<Self, FontError> {
        Self::from_bytes_with_nominal(bytes, DEFAULT_NOMINAL, fallback_name)
    }

    /// Parses, validates, and indexes a font from raw bytes at a custom nominal EM size.
    pub fn from_bytes_with_nominal(
        bytes: Vec<u8>,
        nominal: u16,
        fallback_name: Option<&str>,
    ) -> Result<Self, FontError> {
        let inspection = inspect_font(&bytes)?;
        let face = Face::parse(&bytes, 0).map_err(|err| FontError::ParseFailed(err.to_string()))?;
        let bmp_map = build_bmp_cmap(&face);
        if bmp_map.is_empty() {
            return Err(FontError::NoBmpGlyphs);
        }

        let name = extract_font_name(&face)
            .or_else(|| fallback_name.map(str::to_string))
            .unwrap_or_else(|| inspection.font_id.clone());
        let metadata = build_metadata(&inspection, &face, name, nominal, bmp_map.len());

        Ok(Self {
            bytes: Arc::from(bytes),
            metadata,
            bmp_map,
            outline_cache: Mutex::new(HashMap::new()),
        })
    }

    /// Reads and validates a font file from disk.
    pub fn from_file(path: &Path) -> Result<Self, FontError> {
        let bytes = fs::read(path).map_err(|source| FontError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let fallback = path.file_name().and_then(|n| n.to_str());
        Self::from_bytes(bytes, fallback)
    }

    pub fn metadata(&self) -> &FontMetadata {
        &self.metadata
    }

    /// Returns the BMP glyph index (`GlyphId`) for a character, if mapped.
    pub fn glyph_id(&self, ch: char) -> Option<u16> {
        let code = u16::try_from(u32::from(ch)).ok()?;
        self.bmp_map.get(&code).copied()
    }

    /// Returns all mapped BMP codepoints in ascending order.
    pub fn bmp_codepoints(&self) -> impl Iterator<Item = u16> + '_ {
        self.bmp_map.keys().copied()
    }

    /// Returns cached nominal outline for `ch` (no extra scaling).
    pub fn outline_for_char(&self, ch: char) -> Result<Option<Arc<GlyphOutline>>, FontError> {
        self.outline_for_char_transformed(ch, GlyphTransform::IDENTITY)
    }

    /// Returns cached outline for `ch` with Chinese/English per-codepoint scaling applied.
    pub fn outline_for_char_scaled(
        &self,
        ch: char,
        scaling: FontScaleConfig,
        host_nominal: u16,
        host_asc: i32,
    ) -> Result<Option<Arc<GlyphOutline>>, FontError> {
        let transform = GlyphTransform {
            units: f64::from(host_nominal) / f64::from(self.metadata.nominal),
            scale: scaling.ratio_for_code(u32::from(ch)),
            pivot: GlyphTransform::pivot_for_ascent(host_asc),
        };
        self.outline_for_char_transformed(ch, transform)
    }

    /// Returns cached outline for `ch` under an explicit `GlyphTransform`.
    pub fn outline_for_char_transformed(
        &self,
        ch: char,
        transform: GlyphTransform,
    ) -> Result<Option<Arc<GlyphOutline>>, FontError> {
        let Some(gid) = self.glyph_id(ch) else {
            return Ok(None);
        };
        self.outline_for_glyph_id(gid, transform).map(Some)
    }

    /// Returns cached outline for raw `glyph_id` under `transform`.
    pub fn outline_for_glyph_id(
        &self,
        glyph_id: u16,
        transform: GlyphTransform,
    ) -> Result<Arc<GlyphOutline>, FontError> {
        let key = (transform.cache_key(), glyph_id);
        if let Ok(cache) = self.outline_cache.lock()
            && let Some(hit) = cache.get(&key)
        {
            return Ok(Arc::clone(hit));
        }
        let face =
            Face::parse(&self.bytes, 0).map_err(|err| FontError::ParseFailed(err.to_string()))?;
        self.outline_with_face(&face, glyph_id, transform)
    }

    /// Batch-extracts cached outlines for multiple characters, parsing the SFNT header only once.
    pub fn outlines_for_chars(
        &self,
        chars: impl IntoIterator<Item = char>,
        transform: GlyphTransform,
    ) -> Result<Vec<CharOutline>, FontError> {
        let face =
            Face::parse(&self.bytes, 0).map_err(|err| FontError::ParseFailed(err.to_string()))?;
        let mut out = Vec::new();
        for ch in chars {
            let outline = match self.glyph_id(ch) {
                Some(gid) => Some(self.outline_with_face(&face, gid, transform)?),
                None => None,
            };
            out.push((ch, outline));
        }
        Ok(out)
    }

    fn outline_with_face(
        &self,
        face: &Face<'_>,
        glyph_id: u16,
        transform: GlyphTransform,
    ) -> Result<Arc<GlyphOutline>, FontError> {
        let key = (transform.cache_key(), glyph_id);
        if let Ok(cache) = self.outline_cache.lock()
            && let Some(hit) = cache.get(&key)
        {
            return Ok(Arc::clone(hit));
        }

        let base_key = (GlyphTransform::IDENTITY.cache_key(), glyph_id);
        let base = if let Ok(cache) = self.outline_cache.lock()
            && let Some(hit) = cache.get(&base_key)
        {
            Arc::clone(hit)
        } else {
            let extracted = Arc::new(extract_glyph_outline(
                face,
                GlyphId(glyph_id),
                self.metadata.nominal,
            )?);
            if let Ok(mut cache) = self.outline_cache.lock() {
                cache.insert(base_key, Arc::clone(&extracted));
            }
            extracted
        };

        if transform.is_identity() {
            return Ok(base);
        }

        let transformed = Arc::new(transform_outline(&base, transform));
        if let Ok(mut cache) = self.outline_cache.lock() {
            cache.insert(key, Arc::clone(&transformed));
        }
        Ok(transformed)
    }

    /// Checks whether the font visibly renders `ch` (`hasGlyph` in `font-custom-1914.mjs`).
    pub fn has_visible_glyph(&self, ch: char) -> bool {
        if self.glyph_id(ch).is_none() {
            return false;
        }
        if is_blank_allowed(ch) {
            return true;
        }
        self.outline_for_char(ch)
            .ok()
            .flatten()
            .is_some_and(|outline| !outline.contours.is_empty())
    }

    /// Computes coverage rows for all five game platforms (`fontCoverage`).
    pub fn coverage(&self) -> Vec<CoverageRow> {
        compute_platform_coverage(|ch| self.has_visible_glyph(ch))
    }

    /// Returns deduplicated missing characters from an arbitrary required set.
    pub fn check_required_chars(&self, required: impl IntoIterator<Item = char>) -> Vec<char> {
        missing_required_chars(required, |ch| self.has_visible_glyph(ch))
    }

    /// Builds an SVG preview response for up to 200 characters matching `glyphResponse`.
    pub fn preview_svg(
        &self,
        text: &str,
        scaling: FontScaleConfig,
    ) -> Result<GlyphPreviewResponse, FontError> {
        let mut g = BTreeMap::new();
        let mut missing = Vec::new();
        let mut seen = BTreeSet::new();

        for ch in text.chars().take(200) {
            if ch == '\n' || ch == '\r' || !seen.insert(ch) {
                continue;
            }
            match self.outline_for_char_scaled(
                ch,
                scaling,
                self.metadata.nominal,
                self.metadata.asc,
            )? {
                Some(outline) => {
                    g.insert(
                        ch.to_string(),
                        (outline.advance, contours_to_svg_path(&outline.contours)),
                    );
                }
                None => missing.push(ch.to_string()),
            }
        }

        Ok(GlyphPreviewResponse {
            em: self.metadata.nominal,
            asc: self.metadata.asc,
            desc: self.metadata.desc,
            lead: self.metadata.lead,
            g,
            missing,
        })
    }

    /// Returns the number of cached `(transform, glyph_id)` outlines currently held in memory.
    pub fn cached_outline_count(&self) -> usize {
        self.outline_cache.lock().map_or(0, |c| c.len())
    }
}

fn build_metadata(
    inspection: &FontInspection,
    face: &Face<'_>,
    name: String,
    nominal: u16,
    bmp_glyphs: usize,
) -> FontMetadata {
    let scale = f64::from(nominal) / f64::from(inspection.units_per_em);
    let asc_raw = inspection
        .win_ascent
        .map_or_else(|| f64::from(face.ascender()), f64::from);
    let desc_raw = inspection
        .win_descent
        .map_or_else(|| f64::from(-face.descender()), f64::from);
    let lead_raw = f64::from(face.line_gap());

    FontMetadata {
        font_id: inspection.font_id.clone(),
        name,
        font_type: inspection.font_type,
        fs_type: inspection.fs_type,
        units_per_em: inspection.units_per_em,
        glyphs: inspection.glyphs,
        bmp_glyphs,
        nominal,
        asc: js_round(asc_raw * scale),
        desc: js_round(desc_raw * scale),
        lead: js_round(lead_raw * scale),
    }
}

fn build_bmp_cmap(face: &Face<'_>) -> BTreeMap<u16, u16> {
    let mut map = BTreeMap::new();
    let Some(cmap) = face.tables().cmap else {
        return map;
    };
    for subtable in cmap.subtables {
        if !subtable.is_unicode() {
            continue;
        }
        subtable.codepoints(|cp| {
            if let Ok(code) = u16::try_from(cp)
                && !map.contains_key(&code)
                && let Some(ch) = char::from_u32(cp)
                && let Some(gid) = face.glyph_index(ch)
                && gid.0 != 0
            {
                map.insert(code, gid.0);
            }
        });
    }
    map
}

fn extract_font_name(face: &Face<'_>) -> Option<String> {
    let mut fallback_full = None;
    let mut fallback_family = None;
    for rec in face.names() {
        let Some(text) = rec.to_string() else {
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if rec.name_id == name_id::FULL_NAME {
            if rec.language_id == 0x0409
                || (rec.platform_id == ttf_parser::PlatformId::Macintosh && rec.language_id == 0)
            {
                return Some(trimmed.to_string());
            }
            if fallback_full.is_none() {
                fallback_full = Some(trimmed.to_string());
            }
        } else if rec.name_id == name_id::FAMILY && fallback_family.is_none() {
            fallback_family = Some(trimmed.to_string());
        }
    }
    fallback_full.or(fallback_family)
}
