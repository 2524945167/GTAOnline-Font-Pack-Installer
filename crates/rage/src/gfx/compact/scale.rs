use std::collections::HashMap;

use super::{CompactFont, Error, Outline, Reader, Segment, glyph, to_u32};

impl CompactFont<'_> {
    /// Keep the original outline blob and append only the changed outlines.
    pub fn scale(&self, percent: impl Fn(u16) -> u32) -> Result<Option<Vec<u8>>, Error> {
        let mut shapes = Vec::new();
        let mut offsets = HashMap::new();
        let mut table = self.data[self.table_end..self.table_end + self.glyphs.len() * 8].to_vec();
        let middle = -js_round(f64::from(self.metrics.ascent) * 0.365);
        for (i, &entry) in self.glyphs.iter().enumerate() {
            let size = percent(entry.code);
            if size == 100 {
                continue;
            }
            let factor = f64::from(size) / 100.0;
            let advance = scale_i16(entry.advance, factor)?;
            table[i * 8 + 2..i * 8 + 4].copy_from_slice(&advance.to_le_bytes());
            let offset = if let Some(&offset) = offsets.get(&(entry.offset, size)) {
                offset
            } else {
                let shape = scale_outline(self.outline(entry)?, factor, middle);
                let offset = to_u32(self.table_end + shapes.len())?;
                shapes.extend(glyph::encode(&shape)?);
                offsets.insert((entry.offset, size), offset);
                offset
            };
            table[i * 8 + 4..i * 8 + 8].copy_from_slice(&offset.to_le_bytes());
        }
        if shapes.is_empty() {
            return Ok(None);
        }
        let mut kern = self.data[self.table_end + table.len()..].to_vec();
        let mut reader = Reader::new(&kern);
        let count = glyph::ui30(&mut reader)? as usize;
        let start = reader.pos;
        for index in 0..count {
            let at = start + index * 6;
            let a = u16::from_le_bytes([kern[at], kern[at + 1]]);
            let b = u16::from_le_bytes([kern[at + 2], kern[at + 3]]);
            let factor = f64::from(percent(a).min(percent(b))) / 100.0;
            let advance = scale_i16(i16::from_le_bytes([kern[at + 4], kern[at + 5]]), factor)?;
            kern[at + 4..at + 6].copy_from_slice(&advance.to_le_bytes());
        }
        let mut out = self.id.to_le_bytes().to_vec();
        out.extend(&self.data[..self.table_end]);
        let shape_len = to_u32(self.table_end - self.shape_start + shapes.len())?;
        out[self.shape_start - 2..self.shape_start + 2].copy_from_slice(&shape_len.to_le_bytes());
        out.extend(shapes);
        out.extend(table);
        out.extend(kern);
        Ok(Some(out))
    }
}

fn scale_outline(mut shape: Outline, factor: f64, middle: i32) -> Outline {
    let point = |[x, y]: [i32; 2]| {
        [
            js_round(f64::from(x) * factor),
            js_round(f64::from(y - middle) * factor + f64::from(middle)),
        ]
    };
    for contour in &mut shape.contours {
        contour.start = point(contour.start);
        for segment in &mut contour.segments {
            *segment = match *segment {
                Segment::Line(end) => Segment::Line(point(end)),
                Segment::Quad { control, end } => Segment::Quad {
                    control: point(control),
                    end: point(end),
                },
            };
        }
    }
    Outline::from_contours(shape.contours)
}

fn js_round(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

fn scale_i16(value: i16, factor: f64) -> Result<i16, Error> {
    i16::try_from(js_round(f64::from(value) * factor)).map_err(|_| Error::Limit("CompactFont 字距"))
}
