use std::{collections::BTreeMap, fs, path::Path};

use rage::{
    gfx::{COMPACT_FONT, CompactFont, Font3, Movie, Outline, Segment},
    rpf::Archive,
};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, StrokeDash, Transform};

use crate::{Result, invalid, keys::KeySource};

enum Font<'a> {
    Compact(CompactFont<'a>),
    DefineFont3(Font3),
}

pub fn render(
    keys: &KeySource,
    input: &str,
    name: &str,
    text: &str,
    out: &Path,
    scale: f32,
) -> Result<()> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(invalid("字体缩放必须是有限的正数"));
    }
    let movie = Movie::parse(&read_input(keys, input)?)?;
    let font = find_font(&movie, name)?;
    let (glyphs, units) = glyphs(&font, name, text)?;
    let mut image = Pixmap::new(1700, 164).ok_or_else(|| invalid("无法创建字体画布"))?;
    image.fill(Color::WHITE);
    draw_line(&mut image, &glyphs, text, scale, units, 90.0, true);
    draw_line(
        &mut image,
        &glyphs,
        name,
        label_scale(&glyphs, name, units),
        units,
        90.0 - 232.0 * scale,
        false,
    );
    image
        .save_png(out)
        .map_err(|err| invalid(format!("保存 PNG 失败：{err}")))
}

fn read_input(keys: &KeySource, input: &str) -> Result<Vec<u8>> {
    if Path::new(input).is_file() {
        return Ok(fs::read(input)?);
    }
    let path = input.replace('\\', "/");
    for (at, _) in path.to_ascii_lowercase().match_indices(".rpf/") {
        let (archive, entry) = path.split_at(at + 4);
        if Path::new(archive).is_file() {
            return Ok(Archive::open(archive, keys.load()?)?.read(&entry[1..])?);
        }
    }
    Err(invalid(format!("找不到 GFX 文件或归档：{input}")))
}

fn find_font<'a>(movie: &'a Movie, name: &str) -> Result<Font<'a>> {
    let raw_name = rage::text::encode_latin1(name);
    for tag in &movie.tags {
        match tag.code {
            COMPACT_FONT => {
                let font = CompactFont::parse(&tag.body)?;
                if font.name() == name.as_bytes() || font.name() == raw_name {
                    return Ok(Font::Compact(font));
                }
            }
            75 => {
                let font = Font3::parse(&tag.body)?;
                if font.name == name.as_bytes() || font.name == raw_name {
                    return Ok(Font::DefineFont3(font));
                }
            }
            _ => {}
        }
    }
    Err(invalid(format!("找不到字体：{name}")))
}

type Glyphs = BTreeMap<u16, (f32, Outline)>;

fn glyphs(font: &Font<'_>, name: &str, text: &str) -> Result<(Glyphs, f32)> {
    let wanted: std::collections::BTreeSet<_> = name
        .chars()
        .chain(text.chars())
        .filter_map(|ch| u16::try_from(u32::from(ch)).ok())
        .collect();
    match font {
        Font::Compact(font) => {
            let mut glyphs = Glyphs::new();
            for glyph in font.glyphs().iter().filter(|g| wanted.contains(&g.code)) {
                glyphs.insert(
                    glyph.code,
                    (f32::from(glyph.advance), font.outline(*glyph)?),
                );
            }
            Ok((glyphs, 1.0))
        }
        Font::DefineFont3(font) => Ok((
            font.glyphs
                .iter()
                .filter(|g| wanted.contains(&g.code))
                .map(|g| {
                    let advance = if font.layout.is_some() {
                        f32::from(g.advance)
                    } else {
                        (g.outline.bounds[2] - g.outline.bounds[0]).max(4800) as f32
                    };
                    (g.code, (advance, g.outline.clone()))
                })
                .collect(),
            20.0,
        )),
    }
}

fn label_scale(glyphs: &Glyphs, label: &str, units: f32) -> f32 {
    let height = label
        .chars()
        .filter_map(|ch| glyph(glyphs, ch))
        .map(|(_, outline)| outline.bounds[3] - outline.bounds[1])
        .max()
        .unwrap_or_default();
    if height > 0 {
        14.0 * units / height as f32
    } else {
        17.0 / 1024.0
    }
}

fn draw_line(
    canvas: &mut Pixmap,
    glyphs: &Glyphs,
    text: &str,
    scale: f32,
    units: f32,
    y: f32,
    baseline: bool,
) {
    let mut x = 24.0;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 153, 0, 255);
    if baseline {
        let advance = text
            .chars()
            .map(|ch| glyph(glyphs, ch).map_or(240.0, |(advance, _)| advance / units))
            .sum::<f32>();
        if let Some(line) = Rect::from_xywh(x, y, advance * scale, 1.0) {
            canvas.fill_rect(line, &paint, Transform::identity(), None);
        }
    }
    for ch in text.chars() {
        if let Some((advance, outline)) = glyph(glyphs, ch) {
            if let Some(path) = outline_path(outline) {
                let rgb = if baseline {
                    [17, 17, 17]
                } else {
                    [0, 102, 204]
                };
                paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
                let transform =
                    Transform::from_scale(scale / units, scale / units).post_translate(x, y);
                canvas.fill_path(&path, &paint, FillRule::Winding, transform, None);
            }
            x += advance * scale / units;
        } else {
            missing(canvas, x, y, scale);
            x += 240.0 * scale;
        }
        if x > canvas.width() as f32 {
            break;
        }
    }
}

fn glyph(glyphs: &Glyphs, ch: char) -> Option<&(f32, Outline)> {
    glyphs.get(&u16::try_from(u32::from(ch)).ok()?)
}

fn outline_path(outline: &Outline) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    for contour in &outline.contours {
        let [x, y] = contour.start.map(|p| p as f32);
        path.move_to(x, y);
        for segment in &contour.segments {
            match *segment {
                Segment::Line([x, y]) => path.line_to(x as f32, y as f32),
                Segment::Quad {
                    control: [cx, cy],
                    end: [x, y],
                } => path.quad_to(cx as f32, cy as f32, x as f32, y as f32),
            }
        }
        path.close();
    }
    path.finish()
}

fn missing(canvas: &mut Pixmap, x: f32, y: f32, scale: f32) {
    if let Some(rect) = Rect::from_xywh(
        x + 20.0 * scale,
        y - 180.0 * scale,
        200.0 * scale,
        200.0 * scale,
    ) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 221, 221, 255);
        canvas.fill_rect(rect, &paint, Transform::identity(), None);
        paint.set_color_rgba8(204, 0, 0, 255);
        let stroke = Stroke {
            width: scale,
            dash: StrokeDash::new(vec![8.0 * scale; 2], 0.0),
            ..Stroke::default()
        };
        canvas.stroke_path(
            &PathBuilder::from_rect(rect),
            &paint,
            &stroke,
            Transform::identity(),
            None,
        );
    }
}
