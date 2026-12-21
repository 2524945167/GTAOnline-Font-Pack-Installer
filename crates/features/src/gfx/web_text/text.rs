use std::sync::LazyLock;

use engine::ops::Result;
use rage::gfx::{EditText, StaticText, Tag};
use regex::{Captures, Regex};

use super::{Translation, invalid};
use crate::gfx::{read_u16, take, take_cstr};

static HTML_TAG: LazyLock<Result<Regex>> =
    LazyLock::new(|| regex(r#"<(?:[^<>"']|"[^"]*"|'[^']*')*>"#));
static HTML_ATTR: LazyLock<Result<Regex>> =
    LazyLock::new(|| regex(r#"(\s)([\w:-]+)(\s*=\s*)(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#));
static FONT_FACE: LazyLock<Result<Regex>> =
    LazyLock::new(|| regex(r#"(?i)(<font\b[^>]*?\sface\s*=\s*)(?:"[^"]*"|'[^']*'|[^\s>]+)"#));

fn regex(pattern: &str) -> Result<Regex> {
    Regex::new(pattern).map_err(|error| invalid(&error.to_string()))
}
fn compiled(pattern: &LazyLock<Result<Regex>>) -> Result<&Regex> {
    pattern
        .as_ref()
        .map_err(|error| invalid(&error.to_string()))
}

struct Field<'a> {
    head: &'a [u8],
    flags: u16,
    height: Option<u16>,
    properties: &'a [u8],
    initial: &'a [u8],
    tail: &'a [u8],
}

impl<'a> Field<'a> {
    fn parse(body: &'a [u8]) -> Result<Self> {
        let info = EditText::parse(body)?;
        let flags = info.flags;
        let head = &body[..info.bounds_end];
        let mut cursor = &body[info.bounds_end + 2..];
        if info.font.is_some() {
            take(&mut cursor, 2)?;
        }
        if flags & 0x80 != 0 {
            take_cstr(&mut cursor)?;
        }
        let height = if info.font.is_some() {
            Some(read_u16(&mut cursor)?)
        } else {
            None
        };
        let props = cursor;
        for (mask, len) in [(0x400, 4), (0x200, 2), (0x20, 9)] {
            if flags & mask != 0 {
                take(&mut cursor, len)?;
            }
        }
        take_cstr(&mut cursor)?;
        let properties = &props[..props.len() - cursor.len()];
        let initial = if flags & 0x8000 != 0 {
            take_cstr(&mut cursor)?
        } else {
            &[]
        };
        Ok(Self {
            head,
            flags,
            height,
            properties,
            initial,
            tail: cursor,
        })
    }

    fn encode(&self, font: u16, flags: u16, height: u16, initial: Option<&[u8]>) -> Vec<u8> {
        let mut out = self.head.to_vec();
        out.extend((flags & !0x80).to_be_bytes());
        out.extend(font.to_le_bytes());
        out.extend(height.to_le_bytes());
        out.extend(self.properties);
        if let Some(initial) = initial {
            out.extend(initial);
            out.push(0);
        }
        out.extend(self.tail);
        out
    }
}

pub(super) fn edit(body: &[u8], entry: &Translation, font: u16) -> Result<Vec<u8>> {
    let field = Field::parse(body)?;
    let html = field.flags & 2 != 0;
    if entry.html != Some(html) {
        return Err(invalid("HTML 标志不符"));
    }
    let (translated, size) = if html {
        translated_html(&String::from_utf8_lossy(field.initial), &entry.zh)?
    } else if let [text] = entry.zh.as_slice() {
        (text.clone(), None)
    } else {
        return Err(invalid("普通文本需要一个译文片段"));
    };
    Ok(field.encode(
        font,
        field.flags | 0x8100,
        field.height.or(size).unwrap_or(240),
        Some(translated.as_bytes()),
    ))
}

fn translated_html(original: &str, phrases: &[String]) -> Result<(String, Option<u16>)> {
    let tags = compiled(&HTML_TAG)?;
    let attrs = compiled(&HTML_ATTR)?;
    let mut words = phrases.iter();
    let mut out = String::new();
    let mut size = None;
    let mut previous = 0;
    for tag in tags.find_iter(original) {
        if tag.start() != previous {
            escaped(
                &mut out,
                words.next().ok_or_else(|| invalid("HTML 译文片段不足"))?,
            );
        }
        let html = tag.as_str();
        let font = html
            .as_bytes()
            .get(..5)
            .is_some_and(|name| name.eq_ignore_ascii_case(b"<font"))
            && html
                .as_bytes()
                .get(5)
                .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
        out.push_str(&attrs.replace_all(html, |captures: &Captures<'_>| {
            let name = &captures[2];
            if name.eq_ignore_ascii_case("face") {
                return format!("{}{}{}\"$Font2\"", &captures[1], name, &captures[3]);
            }
            if font
                && size.is_none()
                && name.eq_ignore_ascii_case("size")
                && let Some(px) = (4..=6)
                    .find_map(|i| captures.get(i))
                    .and_then(|m| m.as_str().trim().parse::<f64>().ok())
                && px > 0.0
                && px <= 65535.0 / 20.0
            {
                size = Some((px * 20.0).round() as u16);
            }
            captures[0].to_owned()
        }));
        previous = tag.end();
    }
    if previous < original.len() {
        escaped(
            &mut out,
            words.next().ok_or_else(|| invalid("HTML 译文片段不足"))?,
        );
    }
    if words.next().is_some() {
        return Err(invalid("HTML 译文片段过多"));
    }
    Ok((out, size))
}

fn escaped(out: &mut String, phrase: &str) {
    for ch in phrase.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
}

pub(super) fn rebind(body: &[u8], font: u16) -> Result<Vec<u8>> {
    let field = Field::parse(body)?;
    if field.flags & 0x8002 == 0x8002 {
        let text = String::from_utf8_lossy(field.initial);
        let updated = compiled(&FONT_FACE)?.replace_all(&text, |captures: &Captures<'_>| {
            format!("{}\"$Font2\"", &captures[1])
        });
        let text = if updated == text {
            field.initial
        } else {
            updated.as_bytes()
        };
        return Ok(field.encode(
            font,
            field.flags | 0x101,
            field.height.unwrap_or(240),
            Some(text),
        ));
    }
    let initial = (field.flags & 0x8000 != 0).then_some(field.initial);
    Ok(field.encode(
        font,
        field.flags | 0x101,
        field.height.unwrap_or(240),
        initial,
    ))
}

pub(super) fn static_to_edit(tag: &Tag, translation: &Translation, font: u16) -> Result<Vec<u8>> {
    let [text] = translation.zh.as_slice() else {
        return Err(invalid("静态文本需要一个译文片段"));
    };
    if translation.html.unwrap_or(false) {
        return Err(invalid("静态文本不能包含 HTML 片段"));
    }
    let parsed = StaticText::parse(&tag.body)?;
    let mut records = parsed.records;
    let flags = take(&mut records, 1)?[0];
    if flags & 8 == 0 {
        return Err(invalid("第一条静态文本记录缺少字号"));
    }
    take(&mut records, 2)?;
    let mut color = [0, 0, 0, 255];
    if flags & 4 != 0 {
        let length = if tag.code == 11 { 3 } else { 4 };
        color[..length].copy_from_slice(take(&mut records, length)?);
    }
    for mask in [1, 2] {
        if flags & mask != 0 {
            take(&mut records, 2)?;
        }
    }
    let height = read_u16(&mut records)?;
    let bounds = translate_bounds(parsed.bounds, parsed.matrix)?;
    let mut fields = [0; 20];
    fields[..2].copy_from_slice(&0xed31_u16.to_be_bytes());
    fields[2..4].copy_from_slice(&font.to_le_bytes());
    fields[4..6].copy_from_slice(&height.to_le_bytes());
    fields[6..10].copy_from_slice(&color);
    Ok([
        parsed.id.to_le_bytes().as_slice(),
        &bounds,
        &fields,
        text.as_bytes(),
        &[0],
    ]
    .concat())
}

fn translate_bounds(bounds: &[u8], matrix: &[u8]) -> Result<Vec<u8>> {
    let mut bits = Bits {
        data: matrix,
        at: 0,
    };
    for _ in 0..2 {
        if bits.read(1)? != 0 {
            let width = bits.read(5)? as usize;
            bits.at += width * 2;
        }
    }
    let width = bits.read(5)? as usize;
    let dx = bits.signed(width)?;
    let dy = bits.signed(width)?;
    if dx == 0 && dy == 0 {
        return Ok(bounds.into());
    }
    let mut bits = Bits {
        data: bounds,
        at: 0,
    };
    let width = bits.read(5)? as usize;
    let mut coords = [0; 4];
    for (coord, offset) in coords.iter_mut().zip([dx, dx, dy, dy]) {
        *coord = bits.signed(width)? + offset;
    }
    let width = (1_usize..=31)
        .find(|&n| {
            coords
                .iter()
                .all(|v| (-(1_i64 << (n - 1))..1_i64 << (n - 1)).contains(v))
        })
        .ok_or_else(|| invalid("转换后的 RECT 超出范围"))?;
    let mut out = vec![0; (5 + 4 * width).div_ceil(8)];
    let mut at = 0;
    for (value, count) in std::iter::once((width as i64, 5)).chain(coords.map(|v| (v, width))) {
        for bit in (0..count).rev() {
            out[at / 8] |= (((value >> bit) & 1) as u8) << (7 - at % 8);
            at += 1;
        }
    }
    Ok(out)
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, count: usize) -> Result<i64> {
        let mut value = 0;
        for _ in 0..count {
            let byte = self
                .data
                .get(self.at / 8)
                .ok_or_else(|| invalid("RECT 或 MATRIX 截断"))?;
            value = (value << 1) | i64::from((byte >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Ok(value)
    }
    fn signed(&mut self, count: usize) -> Result<i64> {
        let value = self.read(count)?;
        Ok(if count > 0 && value >= 1 << (count - 1) {
            value - (1 << count)
        } else {
            value
        })
    }
}
