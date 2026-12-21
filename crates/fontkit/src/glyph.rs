use std::{collections::BTreeMap, fmt::Write};

use serde::{Deserialize, Serialize};

use crate::{
    error::FontError,
    outline::{Contour, GlyphOutline, Point, Segment, compute_bbox, js_round},
};

/// Chinese/English font size percentage settings (85–115%, step 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FontScaleConfig {
    pub zh_percent: u32,
    pub en_percent: u32,
}

impl Default for FontScaleConfig {
    fn default() -> Self {
        Self {
            zh_percent: 100,
            en_percent: 100,
        }
    }
}

impl FontScaleConfig {
    pub fn new(zh_percent: u32, en_percent: u32) -> Result<Self, FontError> {
        for pct in [zh_percent, en_percent] {
            if !(85..=115).contains(&pct) || pct % 5 != 0 {
                return Err(FontError::InvalidScalePercent(pct));
            }
        }
        Ok(Self {
            zh_percent,
            en_percent,
        })
    }

    /// Returns the scale multiplier for a Unicode codepoint (`ratio` in `font-custom-1914.mjs`).
    pub fn ratio_for_code(self, code: u32) -> f64 {
        if is_cjk_code(code) {
            f64::from(self.zh_percent) / 100.0
        } else if is_latin_code(code) {
            f64::from(self.en_percent) / 100.0
        } else {
            1.0
        }
    }
}

/// Affine transform applied to a nominal outline (`units`, `scale`, vertical `pivot`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphTransform {
    pub units: f64,
    pub scale: f64,
    pub pivot: i32,
}

impl Default for GlyphTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl GlyphTransform {
    pub const IDENTITY: Self = Self {
        units: 1.0,
        scale: 1.0,
        pivot: 0,
    };

    /// Computes vertical pivot matching `font-custom-1914.mjs`: `-Math.round(hostAsc * 0.365)`.
    pub fn pivot_for_ascent(host_asc: i32) -> i32 {
        -js_round(f64::from(host_asc) * 0.365)
    }

    pub fn is_identity(self) -> bool {
        self.units == 1.0 && self.scale == 1.0
    }

    pub(crate) fn cache_key(self) -> (u64, u64, i32) {
        if self.is_identity() {
            (1.0_f64.to_bits(), 1.0_f64.to_bits(), 0)
        } else {
            (self.units.to_bits(), self.scale.to_bits(), self.pivot)
        }
    }

    fn transform_point(self, p: Point) -> Point {
        let pivot = f64::from(self.pivot);
        Point {
            x: js_round(f64::from(p.x) * self.units * self.scale),
            y: js_round((f64::from(p.y) * self.units - pivot) * self.scale + pivot),
        }
    }
}

/// Applies `transform` to a nominal `GlyphOutline`, recomputing scaled advance and bbox.
pub fn transform_outline(outline: &GlyphOutline, transform: GlyphTransform) -> GlyphOutline {
    if transform.is_identity() {
        return outline.clone();
    }
    let contours: Vec<Contour> = outline
        .contours
        .iter()
        .map(|c| Contour {
            start: transform.transform_point(c.start),
            segments: c
                .segments
                .iter()
                .map(|seg| match *seg {
                    Segment::Line(end) => Segment::Line(transform.transform_point(end)),
                    Segment::Quad { ctrl, end } => Segment::Quad {
                        ctrl: transform.transform_point(ctrl),
                        end: transform.transform_point(end),
                    },
                })
                .collect(),
        })
        .collect();
    let advance = js_round(f64::from(outline.advance) * transform.units * transform.scale);
    let bbox = compute_bbox(&contours);
    GlyphOutline {
        advance,
        bbox,
        contours,
    }
}

/// CJK/fullwidth codepoint classification matching `cjkCode` in `font-custom-1914.mjs`.
pub fn is_cjk_code(code: u32) -> bool {
    code == 0x00B5
        || (0x3000..=0x30FF).contains(&code)
        || (0x3130..=0x318F).contains(&code)
        || (0x3400..=0x9FFF).contains(&code)
        || (0xAC00..=0xD7AF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0xFF01..=0xFF60).contains(&code)
}

/// Latin codepoint classification matching `latina` in `font-custom-1914.mjs`.
pub fn is_latin_code(code: u32) -> bool {
    (0x0020..=0x007E).contains(&code)
        || code == 0x00A0
        || (0x00C0..=0x024F).contains(&code)
        || (0x1E00..=0x1EFF).contains(&code)
}

/// Formats contours into an SVG path string matching Node `glyphResponse`:
/// `M{x} {y}L{x} {y}Q{cx} {cy} {x} {y}Z`.
pub fn contours_to_svg_path(contours: &[Contour]) -> String {
    let mut out = String::new();
    for contour in contours {
        let _ = write!(out, "M{} {}", contour.start.x, contour.start.y);
        for seg in &contour.segments {
            match *seg {
                Segment::Line(p) => {
                    let _ = write!(out, "L{} {}", p.x, p.y);
                }
                Segment::Quad { ctrl, end } => {
                    let _ = write!(out, "Q{} {} {} {}", ctrl.x, ctrl.y, end.x, end.y);
                }
            }
        }
        out.push('Z');
    }
    out
}

/// Preview payload matching Node `glyphResponse`: `{em, asc, desc, lead, g, missing}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlyphPreviewResponse {
    pub em: u16,
    pub asc: i32,
    pub desc: i32,
    pub lead: i32,
    pub g: BTreeMap<String, (i32, String)>,
    pub missing: Vec<String>,
}
