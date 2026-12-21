use swf::{FontFlag, Language};

use super::{Error, Font3, Outline, Segment, Tag};

pub(super) fn tag(font: &Font3) -> Result<Tag, Error> {
    let count =
        u16::try_from(font.glyphs.len()).map_err(|_| Error::Limit("DefineFont3 字形数量"))?;
    let name_len =
        u8::try_from(font.name.len()).map_err(|_| Error::Limit("DefineFont3 名称长度"))?;
    if font.name.contains(&0) || Language::from_u8(font.language).is_none() {
        return Err(Error::Format("DefineFont3 名称或语言无效"));
    }
    let mut outlines = Vec::new();
    let mut offsets = Vec::with_capacity(usize::from(count) + 1);
    for glyph in &font.glyphs {
        offsets.push(outlines.len());
        outlines.extend(shape(&glyph.outline)?);
    }
    offsets.push(outlines.len());
    let wide = outlines.len() + offsets.len() * 2 > usize::from(u16::MAX);
    let width = if wide { 4 } else { 2 };
    let mut flags = FontFlag::from_bits_retain(font.flags);
    flags.set(FontFlag::HAS_LAYOUT, font.layout.is_some());
    flags.set(FontFlag::HAS_WIDE_OFFSETS, wide);
    flags.insert(FontFlag::HAS_WIDE_CODES);
    let mut body = font.id.to_le_bytes().to_vec();
    body.extend([flags.bits(), font.language, name_len]);
    body.extend(&font.name);
    body.extend(count.to_le_bytes());
    let first = width * offsets.len();
    for pos in offsets {
        let at = u32::try_from(first + pos).map_err(|_| Error::Limit("DefineFont3 字形偏移"))?;
        body.extend(&at.to_le_bytes()[..width]);
    }
    body.extend(outlines);
    for glyph in &font.glyphs {
        body.extend(glyph.code.to_le_bytes());
    }
    write_layout(font, &mut body)?;
    Ok(Tag::new(75, body))
}

fn write_layout(font: &Font3, body: &mut Vec<u8>) -> Result<(), Error> {
    if let Some(layout) = &font.layout {
        body.extend(layout.ascent.to_le_bytes());
        body.extend(layout.descent.to_le_bytes());
        body.extend(layout.leading.to_le_bytes());
        for glyph in &font.glyphs {
            body.extend(glyph.advance.to_le_bytes());
        }
        for glyph in &font.glyphs {
            let [x0, y0, x1, y1] = if glyph.outline.contours.is_empty() {
                [0; 4]
            } else {
                glyph.outline.bounds
            };
            let order = [x0, x1, y0, y1];
            let width = signed_width(&order, 1, 31)?;
            let mut bits = Bits::default();
            bits.write(i32::from(width), 5);
            bits.coordinates(&order, width);
            body.extend(bits.bytes);
        }
        let count =
            u16::try_from(layout.kerning.len()).map_err(|_| Error::Limit("DefineFont3 字距表"))?;
        body.extend(count.to_le_bytes());
        for &(left, right, value) in &layout.kerning {
            body.extend(left.to_le_bytes());
            body.extend(right.to_le_bytes());
            body.extend(value.to_le_bytes());
        }
    }
    Ok(())
}

fn shape(outline: &Outline) -> Result<Vec<u8>, Error> {
    let mut bits = Bits::default();
    bits.write(0x10, 8);
    for (index, contour) in outline.contours.iter().enumerate() {
        let mut cursor = contour.start;
        let width = signed_width(&cursor, 1, 31)?;
        bits.write(if index == 0 { 0b000101 } else { 0b000001 }, 6);
        bits.write(i32::from(width), 5);
        bits.coordinates(&cursor, width);
        if index == 0 {
            bits.write(1, 1);
        }
        for &segment in &contour.segments {
            match segment {
                Segment::Line(end) => {
                    let delta = subtract(end, cursor)?;
                    let width = signed_width(&delta, 2, 17)?;
                    bits.write(0b11, 2);
                    bits.write(i32::from(width - 2), 4);
                    bits.write(1, 1);
                    bits.coordinates(&delta, width);
                }
                Segment::Quad { control, end } => {
                    let [x, y] = subtract(control, cursor)?;
                    let [dx, dy] = subtract(end, control)?;
                    let delta = [x, y, dx, dy];
                    let width = signed_width(&delta, 2, 17)?;
                    bits.write(0b10, 2);
                    bits.write(i32::from(width - 2), 4);
                    bits.coordinates(&delta, width);
                }
            }
            cursor = segment.end();
        }
    }
    bits.write(0, 6);
    Ok(bits.bytes)
}

fn subtract([a, b]: [i32; 2], [x, y]: [i32; 2]) -> Result<[i32; 2], Error> {
    let invalid = || Error::Limit("DefineFont3 边偏移");
    Ok([
        a.checked_sub(x).ok_or_else(invalid)?,
        b.checked_sub(y).ok_or_else(invalid)?,
    ])
}

fn signed_width(values: &[i32], min: u8, max: u8) -> Result<u8, Error> {
    (min..=max)
        .find(|&width| {
            let limit = 1 << (width - 1);
            values.iter().all(|value| (-limit..limit).contains(value))
        })
        .ok_or(Error::Limit("DefineFont3 坐标位宽"))
}

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    used: usize,
}

impl Bits {
    fn write(&mut self, value: i32, count: u8) {
        for bit in (0..count).rev() {
            if self.used.is_multiple_of(8) {
                self.bytes.push(0);
            }
            self.bytes[self.used / 8] |= (((value >> bit) & 1) as u8) << (7 - self.used % 8);
            self.used += 1;
        }
    }

    fn coordinates(&mut self, values: &[i32], width: u8) {
        for &value in values {
            self.write(value, width);
        }
    }
}
