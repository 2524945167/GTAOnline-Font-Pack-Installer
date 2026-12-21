use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use fontkit::{FontScaleConfig, GlyphTransform, PLATFORMS};
use rage::gfx::{FontMetrics, Outline, Segment};
use serde::{Deserialize, Serialize};

use super::{
    Result,
    compose_faces::compose,
    invalid,
    recipe::{Assignment, Choice, SizeOptions, Source, position, present_id},
    resolver::{FontCustom, archive_reader},
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlyphRequest {
    pub position: String,
    pub lang: String,
    pub source: Source,
    #[serde(
        default,
        deserialize_with = "present_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub font_id: Option<String>,
    pub text: String,
    pub alias: Option<String>,
    #[serde(flatten)]
    pub sizes: SizeOptions,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlyphResponse {
    pub em: u16,
    pub asc: i16,
    pub desc: i16,
    pub lead: i16,
    pub g: BTreeMap<String, (i32, String)>,
    pub missing: Vec<String>,
    pub glyph_sources: BTreeMap<String, String>,
}

impl FontCustom {
    pub fn glyphs(&self, request: &GlyphRequest) -> Result<GlyphResponse> {
        let position = position(&request.position)?;
        if !PLATFORMS.contains(&request.lang.as_str()) {
            return Err(invalid("字体预览平台无效"));
        }
        let scale = request.sizes.scale()?;
        let choice = Choice {
            source: request.source,
            font_id: request.font_id.clone(),
        };
        choice.validate()?;
        let alias = preview_alias(position, request.alias.as_deref())?;
        let rule = Assignment {
            position,
            choice: &choice,
            alias,
        };
        let resolved = self.with_baseline(|archive, donors| {
            let read = |path: &str| archive_reader(archive, path);
            donors.resolve(&read, &rule, &request.lang)
        })?;
        if choice.source == Source::Vanilla && scale == FontScaleConfig::default() {
            let font = resolved.primary;
            return glyph_response(font.metrics, &request.text, |code| {
                if !font.mapped(code) {
                    return Ok(None);
                }
                let (advance, outline) = (
                    font.advance(code)?,
                    font.outline(code, GlyphTransform::IDENTITY)?,
                );
                Ok(Some((advance, outline, "vanilla")))
            });
        }
        let codes: Vec<_> = request
            .text
            .chars()
            .take(200)
            .filter_map(|c| u16::try_from(u32::from(c)).ok())
            .collect();
        let face = compose(resolved, &rule, &request.lang, request.sizes, Some(&codes))?;
        glyph_response(face.metrics, &request.text, |code| face.glyph(code))
    }
}

fn preview_alias(
    position: &super::catalog::Position,
    requested: Option<&str>,
) -> Result<&'static str> {
    position
        .aliases
        .iter()
        .copied()
        .find(|alias| requested.is_none_or(|wanted| *alias == wanted))
        .ok_or_else(|| invalid("字体预览别名无效"))
}

fn glyph_response(
    metrics: FontMetrics,
    text: &str,
    mut glyph: impl FnMut(u16) -> Result<Option<(i32, Outline, &'static str)>>,
) -> Result<GlyphResponse> {
    let mut out = GlyphResponse {
        em: metrics.nominal,
        asc: metrics.ascent,
        desc: metrics.descent,
        lead: metrics.leading,
        g: BTreeMap::new(),
        glyph_sources: BTreeMap::new(),
        missing: Vec::new(),
    };
    let mut seen = BTreeSet::new();
    for char in text.chars().take(200) {
        if matches!(char, '\n' | '\r') || !seen.insert(char) {
            continue;
        }
        let key = char.to_string();
        let shape = match u16::try_from(u32::from(char)) {
            Ok(code) => glyph(code)?,
            Err(_) => None,
        };
        if let Some((advance, outline, source)) = shape {
            out.g.insert(key.clone(), (advance, svg(&outline)));
            out.glyph_sources.insert(key, source.into());
        } else {
            out.missing.push(key);
        }
    }
    Ok(out)
}

fn svg(outline: &Outline) -> String {
    let mut svg = String::new();
    for contour in &outline.contours {
        let [x, y] = contour.start;
        let _ = write!(svg, "M{x} {y}");
        for segment in &contour.segments {
            match *segment {
                Segment::Line([x, y]) => {
                    let _ = write!(svg, "L{x} {y}");
                }
                Segment::Quad {
                    control: [cx, cy],
                    end: [x, y],
                } => {
                    let _ = write!(svg, "Q{cx} {cy} {x} {y}");
                }
            }
        }
        svg.push('Z');
    }
    svg
}
