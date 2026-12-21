mod glyph;
mod scale;

use std::collections::HashMap;

use super::{Error, reader::Reader};

pub use glyph::{Contour, Outline, Segment};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub code: u16,
    pub advance: i16,
    offset: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontMetrics {
    pub flags: u16,
    pub nominal: u16,
    pub ascent: i16,
    pub descent: i16,
    pub leading: i16,
}

#[derive(Clone, Copy)]
pub struct CompactOutlines {
    start: usize,
    end: usize,
}

impl CompactOutlines {
    pub fn outline(self, body: &[u8], entry: Glyph) -> Result<Outline, Error> {
        let shapes = body
            .get(2..self.end + 2)
            .ok_or(Error::Truncated("字形数据"))?;
        glyph::decode(shapes, entry.offset as usize, self.start)
    }

    pub fn has_contours(self, body: &[u8], entry: Glyph) -> bool {
        let Some(shape) = body.get(entry.offset as usize + 2..self.end + 2) else {
            return false;
        };
        let mut pos = 0;
        for _ in 0..4 {
            let Some(byte) = shape.get(pos) else {
                return false;
            };
            pos += 1 + usize::from(byte & 1);
        }
        shape.get(pos).is_some_and(|&count| count != 0)
    }
}

impl Glyph {
    pub fn outline_offset(self) -> u32 {
        self.offset
    }
}

pub struct CompactFont<'a> {
    id: u16,
    name: &'a [u8],
    metrics: FontMetrics,
    glyphs: Vec<Glyph>,
    data: &'a [u8],
    table_end: usize,
    shape_start: usize,
}

impl<'a> CompactFont<'a> {
    pub fn parse(body: &'a [u8]) -> Result<Self, Error> {
        let mut prefix = Reader::new(body);
        let id = prefix.u16()?;
        let data = prefix.rest();
        let mut read = Reader::new(data);
        let name = read.cstr()?;
        let metrics = FontMetrics {
            flags: read.u16()?,
            nominal: read.u16()?,
            ascent: read.i16()?,
            descent: read.i16()?,
            leading: read.i16()?,
        };
        let count = read.u32()? as usize;
        let shape_len = read.u32()? as usize;
        let shape_start = read.pos;
        read.take(shape_len)?;
        let table_end = read.pos;
        let mut records =
            Reader::new(read.take(count.checked_mul(8).ok_or(Error::Limit("字形表"))?)?);
        let mut glyphs = Vec::with_capacity(count);
        for _ in 0..count {
            let glyph = Glyph {
                code: records.u16()?,
                advance: records.i16()?,
                offset: records.u32()?,
            };
            if !(shape_start..table_end).contains(&(glyph.offset as usize)) {
                return Err(Error::Format("字形偏移越界"));
            }
            glyphs.push(glyph);
        }
        let kern = glyph::ui30(&mut read)? as usize;
        read.take(kern.checked_mul(6).ok_or(Error::Limit("字距表"))?)?;
        Ok(Self {
            id,
            name,
            metrics,
            glyphs,
            data,
            table_end,
            shape_start,
        })
    }

    pub fn id(&self) -> u16 {
        self.id
    }
    pub fn name(&self) -> &[u8] {
        self.name
    }
    pub fn metrics(&self) -> FontMetrics {
        self.metrics
    }
    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }

    pub fn outline(&self, glyph: Glyph) -> Result<Outline, Error> {
        glyph::decode(
            &self.data[..self.table_end],
            glyph.offset as usize,
            self.shape_start,
        )
    }

    pub fn outlines(&self) -> CompactOutlines {
        CompactOutlines {
            start: self.shape_start,
            end: self.table_end,
        }
    }

    pub fn kerning(&self) -> Result<Vec<(u16, u16, i16)>, Error> {
        let mut read = Reader::new(&self.data[self.table_end + self.glyphs.len() * 8..]);
        let count = glyph::ui30(&mut read)?;
        (0..count)
            .map(|_| Ok((read.u16()?, read.u16()?, read.i16()?)))
            .collect()
    }

    /// Preserve the original shared contours and the kerning payload.
    pub fn encode(&self) -> Vec<u8> {
        [self.id.to_le_bytes().as_slice(), self.data].concat()
    }

    pub fn encode_as(&self, id: u16, name: &[u8]) -> Result<Vec<u8>, Error> {
        if name.len() != self.name.len() || name.contains(&0) {
            return Err(Error::Format("原样复制的 CompactFont 别名必须等长"));
        }
        let mut out = self.encode();
        out[..2].copy_from_slice(&id.to_le_bytes());
        out[2..2 + name.len()].copy_from_slice(name);
        Ok(out)
    }
}

/// Every language's GXT text uses U+00B5 as an invisible gap, e.g. between CJK and Latin.
const SPACER: u16 = 0xb5;

impl CompactFont<'_> {
    /// Draws the spacer as a plain space when the face has a real micro sign there.
    /// Returns `None` when the face needs no change.
    pub fn blank_spacer(&self) -> Option<Vec<u8>> {
        let mut out = self.encode();
        let find = |code| self.glyphs.iter().position(|glyph| glyph.code == code);
        let (spacer, space) = (find(SPACER)?, find(0x20)?);
        if !self.outlines().has_contours(&out, self.glyphs[spacer]) {
            return None;
        }
        // Table records are `code, advance, offset`; everything after the code is shared.
        let record = |index: usize| self.table_end + 2 + index * 8;
        out.copy_within(record(space) + 2..record(space) + 8, record(spacer) + 2);
        Some(out)
    }
}

pub struct CompactBuilder {
    pub id: u16,
    pub name: Vec<u8>,
    pub metrics: FontMetrics,
    pub glyphs: Vec<(u16, i16, Outline)>,
    pub kerning: Vec<(u16, u16, i16)>,
}

impl CompactBuilder {
    pub fn from_font(font: &CompactFont<'_>) -> Result<Self, Error> {
        let glyphs = font
            .glyphs()
            .iter()
            .map(|&entry| Ok((entry.code, entry.advance, font.outline(entry)?)))
            .collect::<Result<Vec<_>, Error>>()?;
        let kerning = font.kerning()?;
        Ok(Self {
            id: font.id,
            name: font.name.into(),
            metrics: font.metrics,
            glyphs,
            kerning,
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode_compact(
            self.id,
            &self.name,
            self.metrics,
            &self.kerning,
            self.glyphs.len(),
            self.glyphs
                .iter()
                .map(|(code, advance, outline)| Ok((*code, *advance, outline.encode_compact()?))),
        )
    }
}

impl Outline {
    pub fn encode_compact(&self) -> Result<Vec<u8>, Error> {
        glyph::encode(self)
    }
}

pub fn encode_compact<B: AsRef<[u8]> + Eq + std::hash::Hash>(
    id: u16,
    name: &[u8],
    metrics: FontMetrics,
    kerning: &[(u16, u16, i16)],
    count: usize,
    glyphs: impl IntoIterator<Item = Result<(u16, i16, B), Error>>,
) -> Result<Vec<u8>, Error> {
    if name.contains(&0) {
        return Err(Error::Format("字体名含 NUL"));
    }
    let mut output = id.to_le_bytes().to_vec();
    output.extend(name);
    output.push(0);
    output.extend(metrics.flags.to_le_bytes());
    output.extend(metrics.nominal.to_le_bytes());
    output.extend(metrics.ascent.to_le_bytes());
    output.extend(metrics.descent.to_le_bytes());
    output.extend(metrics.leading.to_le_bytes());
    output.extend(to_u32(count)?.to_le_bytes());
    let shape_length_pos = output.len();
    output.extend([0; 4]);
    let shape_start = output.len();
    let mut seen = HashMap::<B, u32>::new();
    let mut table = Vec::new();
    for entry in glyphs {
        let (code, advance, bytes) = entry?;
        let offset = if let Some(&offset) = seen.get(&bytes) {
            offset
        } else {
            let offset = to_u32(output.len() - 2)?;
            output.extend(bytes.as_ref());
            seen.insert(bytes, offset);
            offset
        };
        table.extend(code.to_le_bytes());
        table.extend(advance.to_le_bytes());
        table.extend(offset.to_le_bytes());
    }
    let length = to_u32(output.len() - shape_start)?;
    output[shape_length_pos..shape_start].copy_from_slice(&length.to_le_bytes());
    if table.len() / 8 != count {
        return Err(Error::Format("字形数量不符"));
    }
    output.extend(table);
    glyph::write_ui30(&mut output, to_u32(kerning.len())?)?;
    for (a, b, amount) in kerning {
        output.extend(a.to_le_bytes());
        output.extend(b.to_le_bytes());
        output.extend(amount.to_le_bytes());
    }
    Ok(output)
}

fn to_u32(size: usize) -> Result<u32, Error> {
    u32::try_from(size).map_err(|_| Error::Limit("CompactFont 长度"))
}
