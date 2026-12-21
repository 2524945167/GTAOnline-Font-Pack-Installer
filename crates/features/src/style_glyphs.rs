//! Glyph outlines for the font style page preview (`glyphs191`): SVG path data read from a
//! kit's own `.gfx` font, so the preview shows exactly what the kit installs.

use std::{collections::VecDeque, fs, io, path::PathBuf};

use engine::kit::Kit;
use rage::gfx::{CompactFont, Movie, Outline, Segment};
use serde_json::{Map, Value, json};

const DEFINE_FONT_COMPACT: u16 = 1005;
const MAX_FACES: usize = 4;
const MAX_CHARS: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum GlyphError {
    #[error("bad glyph request")]
    BadRequest,
    #[error("font face not found")]
    FaceNotFound,
    #[error("{path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Gfx(#[from] rage::gfx::Error),
}

/// Keeps the last few parsed faces; the style page asks for the same face on every keystroke.
#[derive(Default)]
pub struct StyleGlyphs {
    faces: VecDeque<(String, Vec<u8>)>,
}

impl StyleGlyphs {
    /// `request` is `{kit, file, face, text}`; returns `{em, asc, desc, g: {char: [advance, path]}}`.
    pub fn glyphs(&mut self, kits: &[Kit], request: &Value) -> Result<Value, GlyphError> {
        let field = |name| request.get(name).and_then(Value::as_str);
        let (Some(kit), Some(file), Some(face), Some(text)) =
            (field("kit"), field("file"), field("face"), field("text"))
        else {
            return Err(GlyphError::BadRequest);
        };
        let kit = kits
            .iter()
            .find(|k| k.id == kit)
            .ok_or(GlyphError::BadRequest)?;
        if !valid_file_name(file) {
            return Err(GlyphError::BadRequest);
        }
        let key = format!("{}|{file}|{face}", kit.dir.display());
        if !self.faces.iter().any(|(k, _)| *k == key) {
            let body = load_face(&kit.dir.join("data").join(file), face)?;
            if self.faces.len() >= MAX_FACES {
                self.faces.pop_front();
            }
            self.faces.push_back((key.clone(), body));
        }
        let body = self
            .faces
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, body)| body.as_slice())
            .ok_or(GlyphError::FaceNotFound)?;
        render(&CompactFont::parse(body)?, text)
    }
}

fn valid_file_name(file: &str) -> bool {
    file.strip_suffix(".gfx").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

fn load_face(path: &std::path::Path, face: &str) -> Result<Vec<u8>, GlyphError> {
    let bytes = fs::read(path).map_err(|source| GlyphError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let movie = Movie::parse(&bytes)?;
    let wanted: Option<Vec<u8>> = face
        .chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect();
    let wanted = wanted.ok_or(GlyphError::FaceNotFound)?;
    movie
        .tags
        .into_iter()
        .filter(|tag| tag.code == DEFINE_FONT_COMPACT)
        .find(|tag| CompactFont::parse(&tag.body).is_ok_and(|font| font.name() == wanted))
        .map(|tag| tag.body)
        .ok_or(GlyphError::FaceNotFound)
}

fn render(font: &CompactFont<'_>, text: &str) -> Result<Value, GlyphError> {
    let mut seen = Vec::new();
    let mut glyphs = Map::new();
    for ch in text.chars().take(MAX_CHARS) {
        if seen.contains(&ch) {
            continue;
        }
        seen.push(ch);
        let Ok(code) = u16::try_from(u32::from(ch)) else {
            continue;
        };
        let Some(glyph) = font.glyphs().iter().find(|g| g.code == code) else {
            continue;
        };
        let path = svg_path(&font.outline(*glyph)?);
        glyphs.insert(ch.to_string(), json!([glyph.advance, path]));
    }
    let metrics = font.metrics();
    Ok(
        json!({ "em": metrics.nominal, "asc": metrics.ascent, "desc": metrics.descent, "g": glyphs }),
    )
}

fn svg_path(outline: &Outline) -> String {
    let mut out = String::new();
    for contour in &outline.contours {
        let [mut x, mut y] = contour.start;
        out.push_str(&format!("M{x} {y}"));
        for segment in &contour.segments {
            match *segment {
                Segment::Line([nx, ny]) if ny == y && nx != x => out.push_str(&format!("H{nx}")),
                Segment::Line([nx, ny]) if nx == x && ny != y => out.push_str(&format!("V{ny}")),
                Segment::Line([nx, ny]) => out.push_str(&format!("L{nx} {ny}")),
                Segment::Quad {
                    control: [cx, cy],
                    end: [nx, ny],
                } => {
                    out.push_str(&format!("Q{cx} {cy} {nx} {ny}"));
                }
            }
            [x, y] = segment.end();
        }
        out.push('Z');
    }
    out
}
