use std::{collections::BTreeMap, sync::Arc};

use fontkit::{FontFace, GlyphTransform};
use rage::gfx::{CompactFont, CompactOutlines, Contour, FontMetrics, Glyph, Outline, Segment};

use super::{Result, invalid};

pub(super) struct Face {
    pub name: String,
    pub file: Option<String>,
    pub metrics: FontMetrics,
    pub codes: Vec<u16>,
    pub kerning: Vec<(u16, u16, i16)>,
    data: FaceData,
}

enum FaceData {
    Compact {
        raw: Arc<[u8]>,
        shapes: CompactOutlines,
        index: BTreeMap<u16, Glyph>,
    },
    Imported(Arc<FontFace>),
}

impl Face {
    pub fn compact(raw: Arc<[u8]>, file: String) -> Result<Self> {
        let font = CompactFont::parse(&raw)?;
        let name = latin1(font.name());
        let metrics = font.metrics();
        let codes = font.glyphs().iter().map(|g| g.code).collect();
        let index = font.glyphs().iter().map(|&g| (g.code, g)).collect();
        let kerning = font.kerning()?;
        let shapes = font.outlines();
        Ok(Self {
            name,
            file: Some(file),
            metrics,
            codes,
            kerning,
            data: FaceData::Compact { raw, shapes, index },
        })
    }

    pub fn imported(font: Arc<FontFace>) -> Result<Self> {
        let info = font.metadata();
        let metric = |value| i16::try_from(value).map_err(|_| invalid("导入字体度量超出范围"));
        let metrics = FontMetrics {
            flags: 0,
            nominal: info.nominal,
            ascent: metric(info.asc)?,
            descent: metric(info.desc)?,
            leading: metric(info.lead)?,
        };
        Ok(Self {
            name: info.name.clone(),
            file: None,
            metrics,
            codes: font.bmp_codepoints().collect(),
            kerning: Vec::new(),
            data: FaceData::Imported(font),
        })
    }

    pub fn raw(&self) -> Option<&[u8]> {
        match &self.data {
            FaceData::Compact { raw, .. } => Some(raw),
            FaceData::Imported(_) => None,
        }
    }

    pub fn mapped(&self, code: u16) -> bool {
        match &self.data {
            FaceData::Compact { index, .. } => index.contains_key(&code),
            FaceData::Imported(font) => character(code).and_then(|ch| font.glyph_id(ch)).is_some(),
        }
    }

    pub fn visible(&self, code: u16) -> bool {
        match &self.data {
            FaceData::Compact { raw, shapes, index } => index
                .get(&code)
                .is_some_and(|&glyph| blank_allowed(code) || shapes.has_contours(raw, glyph)),
            FaceData::Imported(font) => character(code).is_some_and(|ch| {
                font.glyph_id(ch).is_some()
                    && (blank_allowed(code)
                        || font
                            .outline_for_char(ch)
                            .ok()
                            .flatten()
                            .is_some_and(|shape| !shape.contours.is_empty()))
            }),
        }
    }

    pub fn advance(&self, code: u16) -> Result<i32> {
        match &self.data {
            FaceData::Compact { index, .. } => Ok(i32::from(index[&code].advance)),
            FaceData::Imported(font) => {
                let ch = character(code).ok_or_else(|| invalid("无效的字体字符"))?;
                let glyph = font
                    .outline_for_char(ch)?
                    .ok_or_else(|| invalid("导入字体缺少字形"))?;
                Ok(glyph.advance)
            }
        }
    }

    pub fn outline_key(&self, code: u16) -> u32 {
        match &self.data {
            FaceData::Compact { index, .. } => index[&code].outline_offset(),
            FaceData::Imported(font) => character(code)
                .and_then(|ch| font.glyph_id(ch))
                .map_or(u32::from(code), u32::from),
        }
    }

    pub fn outline(&self, code: u16, transform: GlyphTransform) -> Result<Outline> {
        match &self.data {
            FaceData::Compact { raw, shapes, index } => {
                let mut outline = shapes.outline(raw, index[&code])?;
                transform_compact(&mut outline, transform);
                Ok(outline)
            }
            FaceData::Imported(font) => {
                let ch = character(code).ok_or_else(|| invalid("无效的字体字符"))?;
                let outline = font
                    .outline_for_char_transformed(ch, transform)?
                    .ok_or_else(|| invalid("导入字体缺少字形"))?;
                let contours = outline
                    .contours
                    .iter()
                    .map(|c| Contour {
                        start: [c.start.x, c.start.y],
                        segments: c
                            .segments
                            .iter()
                            .map(|s| match *s {
                                fontkit::Segment::Line(p) => Segment::Line([p.x, p.y]),
                                fontkit::Segment::Quad { ctrl, end } => Segment::Quad {
                                    control: [ctrl.x, ctrl.y],
                                    end: [end.x, end.y],
                                },
                            })
                            .collect(),
                    })
                    .collect();
                Ok(Outline::from_contours(contours))
            }
        }
    }
}

fn transform_compact(outline: &mut Outline, transform: GlyphTransform) {
    let pivot = f64::from(transform.pivot);
    let point = |[x, y]: [i32; 2]| {
        [
            super::js_round(f64::from(x) * transform.units * transform.scale),
            super::js_round((f64::from(y) * transform.units - pivot) * transform.scale + pivot),
        ]
    };
    if !transform.is_identity() {
        for contour in &mut outline.contours {
            contour.start = point(contour.start);
            for seg in &mut contour.segments {
                *seg = match *seg {
                    Segment::Line(end) => Segment::Line(point(end)),
                    Segment::Quad { control, end } => Segment::Quad {
                        control: point(control),
                        end: point(end),
                    },
                };
            }
        }
    }
    *outline = Outline::from_contours(std::mem::take(&mut outline.contours));
}

pub(super) fn character(code: u16) -> Option<char> {
    char::from_u32(u32::from(code))
}

pub(super) fn whitespace(code: u16) -> bool {
    matches!(code, 0x0009..=0x000d | 0x0020 | 0x00a0 | 0x1680 | 0x2000..=0x200a |
        0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

/// U+00B5 is included because GXT text uses it as an invisible gap; `blank_spacer` has
/// already emptied it in library faces.
pub(super) fn blank_allowed(code: u16) -> bool {
    whitespace(code)
        || matches!(code, 0..=31 | 0x7f..=0x9f | 0xe000..=0xf8ff | 0x200b..=0x200f | 0xad | 0xb5)
}

pub(super) fn latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}
