use super::super::{Error, reader::Reader};

const WIDTHS: [u32; 16] = [12, 20, 12, 20, 6, 10, 14, 18, 5, 7, 9, 11, 13, 15, 17, 19];
const LENGTHS: [usize; 16] = [2, 3, 2, 3, 2, 3, 4, 5, 3, 4, 5, 6, 7, 8, 9, 10];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub bounds: [i32; 4],
    pub contours: Vec<Contour>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contour {
    pub start: [i32; 2],
    pub segments: Vec<Segment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    Line([i32; 2]),
    Quad { control: [i32; 2], end: [i32; 2] },
}

impl Outline {
    pub fn from_contours(contours: Vec<Contour>) -> Self {
        let mut bounds = [16383, 16383, -16383, -16383];
        for p in contours
            .iter()
            .flat_map(|c| std::iter::once(c.start).chain(c.segments.iter().map(|s| s.end())))
        {
            bounds = [
                bounds[0].min(p[0]),
                bounds[1].min(p[1]),
                bounds[2].max(p[0]),
                bounds[3].max(p[1]),
            ];
        }
        Self { bounds, contours }
    }
}

impl Segment {
    pub fn end(self) -> [i32; 2] {
        match self {
            Self::Line(p) | Self::Quad { end: p, .. } => p,
        }
    }
}

fn si15(input: &mut Reader<'_>) -> Result<i32, Error> {
    let b = input.u8()?;
    Ok(if b & 1 == 0 {
        i32::from((b as i8) >> 1)
    } else {
        i32::from(i16::from_le_bytes([b, input.u8()?]) >> 1)
    })
}

fn ui15(input: &mut Reader<'_>) -> Result<u16, Error> {
    let b = input.u8()?;
    Ok(if b & 1 == 0 {
        u16::from(b >> 1)
    } else {
        u16::from_le_bytes([b, input.u8()?]) >> 1
    })
}

pub(super) fn ui30(input: &mut Reader<'_>) -> Result<u32, Error> {
    let b = input.u8()?;
    let count = usize::from(b & 3);
    let mut bytes = [0; 4];
    bytes[0] = b;
    bytes[1..=count].copy_from_slice(input.take(count)?);
    Ok(u32::from_le_bytes(bytes) >> 2)
}

pub(super) fn decode(data: &[u8], offset: usize, shape_start: usize) -> Result<Outline, Error> {
    let mut read = Reader::new(data.get(offset..).ok_or(Error::Truncated("字形"))?);
    let bounds = [
        si15(&mut read)?,
        si15(&mut read)?,
        si15(&mut read)?,
        si15(&mut read)?,
    ];
    let count = ui15(&mut read)?;
    let mut contours = Vec::new();
    for _ in 0..count {
        let start = [si15(&mut read)?, si15(&mut read)?];
        let info = ui30(&mut read)?;
        let segments = if info & 1 == 0 {
            edges(&mut read, start, info >> 1)?
        } else {
            let address = (info >> 1) as usize;
            if address < shape_start {
                return Err(Error::Format("共享轮廓偏移越界"));
            }
            let mut shared = Reader::new(data.get(address..).ok_or(Error::Truncated("共享轮廓"))?);
            let length = ui30(&mut shared)?;
            edges(&mut shared, start, length >> 1)?
        };
        contours.push(Contour { start, segments });
    }
    Ok(Outline { bounds, contours })
}

fn edges(read: &mut Reader<'_>, mut cursor: [i32; 2], count: u32) -> Result<Vec<Segment>, Error> {
    if count as usize > read.rest().len() / 2 {
        return Err(Error::Truncated("轮廓边"));
    }
    let mut segments = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let [first, ..] = *read
            .rest()
            .first_chunk::<1>()
            .ok_or(Error::Truncated("轮廓边"))?;
        let kind = usize::from(first & 15);
        let len = LENGTHS[kind];
        let mut bytes = [0; 16];
        bytes[..len].copy_from_slice(read.take(len)?);
        let packed = u128::from_le_bytes(bytes);
        let width = WIDTHS[kind];
        let delta = |i: u32| -> i32 {
            let n = ((packed >> (4 + i * width)) & ((1 << width) - 1)) as i32;
            (n << (32 - width)) >> (32 - width)
        };
        let segment = match kind {
            0..=1 => Segment::Line([add(cursor[0], delta(0))?, cursor[1]]),
            2..=3 => Segment::Line([cursor[0], add(cursor[1], delta(0))?]),
            4..=7 => Segment::Line([add(cursor[0], delta(0))?, add(cursor[1], delta(1))?]),
            _ => {
                let control = [add(cursor[0], delta(0))?, add(cursor[1], delta(1))?];
                let end = [add(control[0], delta(2))?, add(control[1], delta(3))?];
                Segment::Quad { control, end }
            }
        };
        cursor = segment.end();
        segments.push(segment);
    }
    Ok(segments)
}

fn add(a: i32, b: i32) -> Result<i32, Error> {
    a.checked_add(b).ok_or(Error::Limit("字形坐标"))
}

fn write_si15(out: &mut Vec<u8>, x: i32) -> Result<(), Error> {
    if !fits(x, 15) {
        return Err(Error::Limit("SI15"));
    }
    if fits(x, 7) {
        out.push((x << 1) as u8);
    } else {
        out.extend((((x << 1) | 1) as i16).to_le_bytes());
    }
    Ok(())
}

pub(super) fn write_ui30(out: &mut Vec<u8>, value: u32) -> Result<(), Error> {
    if value >= 1 << 30 {
        return Err(Error::Limit("UI30"));
    }
    let count = match value {
        0..64 => 0,
        64..16384 => 1,
        16384..4194304 => 2,
        _ => 3,
    };
    out.extend_from_slice(&((value << 2) | count as u32).to_le_bytes()[..=count]);
    Ok(())
}

pub(super) fn encode(outline: &Outline) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    for coordinate in outline.bounds {
        write_si15(&mut out, coordinate)?;
    }
    let count = u16::try_from(outline.contours.len()).map_err(|_| Error::Limit("轮廓数量"))?;
    if count >= 1 << 15 {
        return Err(Error::Limit("轮廓数量"));
    }
    if count < 128 {
        out.push((count << 1) as u8);
    } else {
        out.extend(((count << 1) | 1).to_le_bytes());
    }
    for contour in &outline.contours {
        write_si15(&mut out, contour.start[0])?;
        write_si15(&mut out, contour.start[1])?;
        let count = u32::try_from(contour.segments.len()).map_err(|_| Error::Limit("边数量"))?;
        write_ui30(
            &mut out,
            count.checked_mul(2).ok_or(Error::Limit("边数量"))?,
        )?;
        let mut previous = contour.start;
        for &segment in &contour.segments {
            write_edge(&mut out, previous, segment)?;
            previous = segment.end();
        }
    }
    Ok(out)
}

fn write_edge(out: &mut Vec<u8>, start: [i32; 2], segment: Segment) -> Result<(), Error> {
    let delta = |end: [i32; 2], from: [i32; 2]| -> Result<[i32; 2], Error> {
        Ok([
            end[0].checked_sub(from[0]).ok_or(Error::Limit("边偏移"))?,
            end[1].checked_sub(from[1]).ok_or(Error::Limit("边偏移"))?,
        ])
    };
    let (kinds, values): (_, Vec<i32>) = match segment {
        Segment::Line(end) => match delta(end, start)? {
            [x, 0] => (0..2, vec![x]),
            [0, y] => (2..4, vec![y]),
            [x, y] => (4..8, vec![x, y]),
        },
        Segment::Quad { control, end } => {
            let [a, b] = delta(control, start)?;
            let [c, d] = delta(end, control)?;
            (8..16, vec![a, b, c, d])
        }
    };
    let kind = kinds
        .into_iter()
        .find(|&k| values.iter().all(|&x| fits(x, WIDTHS[k])))
        .ok_or(Error::Limit("CompactFont 边偏移"))?;
    let width = WIDTHS[kind];
    let mut packed = kind as u128;
    for (index, value) in values.into_iter().enumerate() {
        packed |= ((value as u128) & ((1 << width) - 1)) << (4 + index as u32 * width);
    }
    out.extend_from_slice(&packed.to_le_bytes()[..LENGTHS[kind]]);
    Ok(())
}

fn fits(x: i32, width: u32) -> bool {
    let max = 1 << (width - 1);
    (-max..max).contains(&x)
}
