use super::{Error, reader::Reader, rect_len};

pub struct EditText {
    pub id: u16,
    pub bounds_end: usize,
    pub flags: u16,
    pub font: Option<u16>,
}

impl EditText {
    pub fn parse(body: &[u8]) -> Result<Self, Error> {
        let mut read = Reader::new(body);
        let id = read.u16()?;
        let len = rect_len(read.rest())?;
        read.take(len)?;
        let bounds_end = read.pos;
        let flags = u16::from_be_bytes(read.array()?);
        let font = if flags & 0x100 != 0 {
            Some(read.u16()?)
        } else {
            None
        };
        Ok(Self {
            id,
            bounds_end,
            flags,
            font,
        })
    }

    pub fn set_font(body: &mut [u8], font: u16) -> Result<(), Error> {
        let text = Self::parse(body)?;
        if text.font.is_none() {
            return Err(Error::Format("DefineEditText 缺少 HasFont"));
        }
        body[text.bounds_end + 2..text.bounds_end + 4].copy_from_slice(&font.to_le_bytes());
        Ok(())
    }
}

pub struct StaticText<'a> {
    pub id: u16,
    pub bounds: &'a [u8],
    pub matrix: &'a [u8],
    pub glyph_bits: u8,
    pub advance_bits: u8,
    pub records: &'a [u8],
    body: &'a [u8],
}

#[derive(Debug, PartialEq, Eq)]
pub struct TextRecord {
    pub font: Option<u16>,
    pub height: Option<i32>,
    pub color: Option<[u8; 4]>,
    pub x_offset: Option<i32>,
    pub y_offset: Option<i32>,
    pub glyphs: Vec<TextGlyph>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TextGlyph {
    pub index: u32,
    pub advance: i32,
}

impl<'a> StaticText<'a> {
    pub fn parse(body: &'a [u8]) -> Result<Self, Error> {
        let mut read = Reader::new(body);
        let id = read.u16()?;
        let len = rect_len(read.rest())?;
        let bounds = read.take(len)?;
        let matrix = read.take(matrix_len(read.rest())?)?;
        let glyph_bits = read.u8()?;
        let advance_bits = read.u8()?;
        if glyph_bits > 32 || advance_bits > 32 {
            return Err(Error::Format("DefineText 字形位宽大于 32"));
        }
        let records = read.rest();
        if records.last() != Some(&0) {
            return Err(Error::Truncated("DefineText 记录终止符"));
        }
        Ok(Self {
            id,
            bounds,
            matrix,
            glyph_bits,
            advance_bits,
            records,
            body,
        })
    }

    pub fn decode_records(&self, tag_code: u16) -> Result<Vec<TextRecord>, Error> {
        let version = match tag_code {
            11 => 1,
            33 => 2,
            _ => return Err(Error::Format("非 DefineText 标签")),
        };
        let text = swf::read::Reader::new(self.body, 9)
            .read_define_text(version)
            .map_err(|_| Error::Format("DefineText 记录"))?;
        Ok(text
            .records
            .into_iter()
            .map(|record| TextRecord {
                font: record.font_id,
                height: record.height.map(swf::Twips::get),
                color: record
                    .color
                    .map(|color| [color.r, color.g, color.b, color.a]),
                x_offset: record.x_offset.map(swf::Twips::get),
                y_offset: record.y_offset.map(swf::Twips::get),
                glyphs: record
                    .glyphs
                    .into_iter()
                    .map(|glyph| TextGlyph {
                        index: glyph.index,
                        advance: glyph.advance,
                    })
                    .collect(),
            })
            .collect())
    }
}

fn matrix_len(bytes: &[u8]) -> Result<usize, Error> {
    let mut pos = 0;
    for _ in 0..2 {
        if bits(bytes, &mut pos, 1)? != 0 {
            pos += bits(bytes, &mut pos, 5)? * 2;
        }
    }
    pos += bits(bytes, &mut pos, 5)? * 2;
    let len = pos.div_ceil(8);
    if len > bytes.len() {
        return Err(Error::Truncated("MATRIX"));
    }
    Ok(len)
}

fn bits(bytes: &[u8], pos: &mut usize, count: usize) -> Result<usize, Error> {
    let mut value = 0;
    for _ in 0..count {
        let byte = bytes.get(*pos / 8).ok_or(Error::Truncated("MATRIX"))?;
        value = (value << 1) | usize::from((byte >> (7 - *pos % 8)) & 1);
        *pos += 1;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_static_text_style_and_glyph_records() {
        let data = [
            1, 0, 0, 0, 1, 2, 0x8c, 2, 0, 0x11, 0x22, 0x33, 0x2c, 1, 1, 0xe0, 0,
        ];
        let text = StaticText::parse(&data).unwrap();
        assert_eq!(text.id, 1);
        assert_eq!(
            text.decode_records(11).unwrap(),
            [TextRecord {
                font: Some(2),
                height: Some(300),
                color: Some([0x11, 0x22, 0x33, 0xff]),
                x_offset: None,
                y_offset: None,
                glyphs: vec![TextGlyph {
                    index: 1,
                    advance: -1
                }],
            }]
        );
        assert!(StaticText::parse(&data[..data.len() - 1]).is_err());
    }
}
