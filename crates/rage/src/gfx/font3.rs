mod encode;

use super::{Contour, Error, Outline, Segment, Tag};
use swf::{Glyph, PointDelta, ShapeRecord, Twips};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font3Glyph {
    pub code: u16,
    pub advance: i16,
    pub outline: Outline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font3Layout {
    pub ascent: u16,
    pub descent: u16,
    pub leading: i16,
    pub kerning: Vec<(u16, u16, i16)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font3 {
    pub id: u16,
    pub name: Vec<u8>,
    pub flags: u8,
    pub language: u8,
    pub layout: Option<Font3Layout>,
    pub glyphs: Vec<Font3Glyph>,
}

impl Font3 {
    pub fn parse(body: &[u8]) -> Result<Self, Error> {
        let font = swf::read::Reader::new(body, 9)
            .read_define_font_2(3)
            .map_err(|_| Error::Format("DefineFont3"))?;
        Ok(Self {
            id: font.id,
            name: font.name.as_bytes().into(),
            flags: font.flags.bits(),
            language: font.language as u8,
            layout: font.layout.map(|layout| Font3Layout {
                ascent: layout.ascent,
                descent: layout.descent,
                leading: layout.leading,
                kerning: layout
                    .kerning
                    .into_iter()
                    .map(|item| {
                        (
                            item.left_code,
                            item.right_code,
                            item.adjustment.get() as i16,
                        )
                    })
                    .collect(),
            }),
            glyphs: font
                .glyphs
                .iter()
                .map(decode_glyph)
                .collect::<Result<_, _>>()?,
        })
    }

    pub fn encode(&self) -> Result<Tag, Error> {
        encode::tag(self)
    }
}

fn decode_glyph(glyph: &Glyph) -> Result<Font3Glyph, Error> {
    let mut cursor = [0, 0];
    let mut contours = Vec::new();
    let mut curve = Contour {
        start: cursor,
        segments: Vec::new(),
    };
    for record in &glyph.shape_records {
        match record {
            ShapeRecord::StyleChange(style) => {
                if let Some(point) = style.move_to {
                    if !curve.segments.is_empty() {
                        contours.push(curve);
                    }
                    cursor = [point.x.get(), point.y.get()];
                    curve = Contour {
                        start: cursor,
                        segments: Vec::new(),
                    };
                }
            }
            ShapeRecord::StraightEdge { delta } => {
                cursor = add(cursor, *delta)?;
                curve.segments.push(Segment::Line(cursor));
            }
            ShapeRecord::CurvedEdge {
                control_delta,
                anchor_delta,
            } => {
                let control = add(cursor, *control_delta)?;
                cursor = add(control, *anchor_delta)?;
                curve.segments.push(Segment::Quad {
                    control,
                    end: cursor,
                });
            }
        }
    }
    if !curve.segments.is_empty() {
        contours.push(curve);
    }
    let mut outline = Outline::from_contours(contours);
    if let Some(rect) = &glyph.bounds {
        outline.bounds = [
            rect.x_min.get(),
            rect.y_min.get(),
            rect.x_max.get(),
            rect.y_max.get(),
        ];
    }
    Ok(Font3Glyph {
        code: glyph.code,
        advance: glyph.advance as i16,
        outline,
    })
}

fn add([a, b]: [i32; 2], delta: PointDelta<Twips>) -> Result<[i32; 2], Error> {
    let limit = || Error::Limit("DefineFont3 坐标");
    Ok([
        a.checked_add(delta.dx.get()).ok_or_else(limit)?,
        b.checked_add(delta.dy.get()).ok_or_else(limit)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_neutral_outlines() {
        let outline = Outline::from_contours(vec![Contour {
            start: [10, -20],
            segments: vec![
                Segment::Quad {
                    control: [11, 14],
                    end: [25, 26],
                },
                Segment::Line([10, -20]),
            ],
        }]);
        let font = Font3 {
            id: 19,
            name: b"Test".to_vec(),
            flags: 0,
            language: 4,
            glyphs: vec![Font3Glyph {
                code: 0x5b57,
                advance: 500,
                outline,
            }],
            layout: Some(Font3Layout {
                ascent: 5000,
                descent: 1000,
                leading: -20,
                kerning: vec![(0x5b57, 0x5b57, -5)],
            }),
        };
        let tag = font.encode().unwrap();
        let decoded = Font3::parse(&tag.body).unwrap();
        assert_eq!(font.name, decoded.name);
        assert_eq!(font.layout, decoded.layout);
        assert_eq!(font.glyphs, decoded.glyphs);
        assert_eq!(tag.body, decoded.encode().unwrap().body);
        assert!(Font3::parse(&tag.body[..12]).is_err());
    }

    #[test]
    fn uses_wide_offsets_when_the_table_and_shapes_cross_64_kib() {
        let font = Font3 {
            id: 2,
            name: b"Wide".to_vec(),
            flags: 0,
            language: 0,
            layout: None,
            glyphs: (0..17_000)
                .map(|code| Font3Glyph {
                    code,
                    advance: 0,
                    outline: Outline::from_contours(Vec::new()),
                })
                .collect(),
        };
        let tag = font.encode().unwrap();
        let read = Font3::parse(&tag.body).unwrap();
        assert_ne!(read.flags & swf::FontFlag::HAS_WIDE_OFFSETS.bits(), 0);
        assert_eq!(read.glyphs, font.glyphs);
    }
}
