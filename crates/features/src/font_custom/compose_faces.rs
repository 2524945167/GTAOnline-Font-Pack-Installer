use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use fontkit::{FontScaleConfig, GlyphTransform, PLATFORM_SAMPLES};
use indexmap::{IndexMap, IndexSet};
use rage::gfx::{CompactFont, FontMetrics, Outline, encode_compact};

use super::{
    Result,
    catalog::Kind,
    face::{Face, blank_allowed, whitespace},
    invalid, js_round,
    recipe::{Assignment, SizeOptions, Source},
    resolver::Resolved,
};

const DIGITS: &str = "0123456789";

#[derive(Clone, Copy)]
enum FromFace {
    Primary,
    Original,
    Donor,
}

pub(super) struct Composed {
    resolved: Resolved,
    selected: BTreeMap<u16, FromFace>,
    pub required_count: usize,
    pub origins: IndexMap<String, usize>,
    pub metrics: FontMetrics,
    pub same: bool,
    scale: FontScaleConfig,
    fixed_advance: f64,
    primary_source: &'static str,
}

impl Composed {
    pub fn build(&self, name: &str, id: u16, outlines: &mut OutlineCache) -> Result<Vec<u8>> {
        if self.same
            && let Some(raw) = self.resolved.primary.raw()
            && name.len() == self.resolved.primary.name.len()
        {
            return Ok(CompactFont::parse(raw)?.encode_as(id, name.as_bytes())?);
        }
        let mut prepared = Vec::with_capacity(self.selected.len());
        for (&code, &source) in &self.selected {
            let face = self.face(source);
            let bytes = outlines.get(face, code, self.transform(face, code))?;
            let advance = i16::try_from(self.advance(face, code)?)
                .map_err(|_| invalid(format!("字宽超出范围：U+{code:X}")))?;
            prepared.push((code, advance, bytes));
        }
        let kerning = self.kerning()?;
        Ok(encode_compact(
            id,
            name.as_bytes(),
            self.metrics,
            &kerning,
            prepared.len(),
            prepared.into_iter().map(Ok),
        )?)
    }

    pub fn glyph(&self, code: u16) -> Result<Option<(i32, Outline, &'static str)>> {
        let Some(&source) = self.selected.get(&code) else {
            return Ok(None);
        };
        let face = self.face(source);
        let outline = face.outline(code, self.transform(face, code))?;
        Ok(Some((
            self.advance(face, code)?,
            outline,
            self.origin(source),
        )))
    }

    fn kerning(&self) -> Result<Vec<(u16, u16, i16)>> {
        let units = self.units(&self.resolved.primary);
        self.resolved
            .primary
            .kerning
            .iter()
            .filter(|(a, b, _)| {
                matches!(self.selected.get(a), Some(FromFace::Primary))
                    && matches!(self.selected.get(b), Some(FromFace::Primary))
            })
            .map(|&(a, b, value)| {
                let amount = i16::try_from(js_round(
                    f64::from(value) * units * self.scale.ratio_for_code(u32::from(a)),
                ))
                .map_err(|_| invalid("字距超出范围"))?;
                Ok((a, b, amount))
            })
            .collect()
    }

    fn face(&self, source: FromFace) -> &Face {
        match source {
            FromFace::Primary => &self.resolved.primary,
            FromFace::Original => &self.resolved.original,
            FromFace::Donor => &self.resolved.donor,
        }
    }

    fn count_origins(&mut self, codes: &[u16]) {
        for &code in codes {
            if let Some(&source) = self.selected.get(&code) {
                let origin = self.origin(source);
                *self.origins.entry(origin.into()).or_default() += 1;
            }
        }
    }

    fn origin(&self, source: FromFace) -> &'static str {
        match source {
            FromFace::Primary => self.primary_source,
            FromFace::Original => "vanilla",
            FromFace::Donor => "supplement",
        }
    }

    fn units(&self, face: &Face) -> f64 {
        f64::from(self.metrics.nominal) / f64::from(face.metrics.nominal)
    }

    fn transform(&self, face: &Face, code: u16) -> GlyphTransform {
        GlyphTransform {
            units: self.units(face),
            scale: self.scale.ratio_for_code(u32::from(code)),
            pivot: GlyphTransform::pivot_for_ascent(i32::from(self.metrics.ascent)),
        }
    }

    fn advance(&self, face: &Face, code: u16) -> Result<i32> {
        let advance = if self.fixed_advance != 0.0 && (48..=57).contains(&code) {
            self.fixed_advance
        } else {
            f64::from(face.advance(code)?) * self.units(face)
        };
        Ok(js_round(
            advance * self.scale.ratio_for_code(u32::from(code)),
        ))
    }
}

pub(super) fn compose(
    resolved: Resolved,
    rule: &Assignment<'_>,
    lang: &str,
    sizes: SizeOptions,
    preview: Option<&[u16]>,
) -> Result<Composed> {
    let scale = sizes.scale()?;
    let imported = rule.choice.source == Source::Import;
    let fixed_digits = imported && rule.position.kind == Kind::Timer;
    let required = requirements(&resolved, lang, imported);
    check_coverage(&resolved, &required, imported, rule.position.id, lang)?;
    let required_count = required.len();
    let same_possible = can_reuse_primary(&resolved, &required, scale, imported, preview);
    let mut wanted = required;
    wanted.extend(resolved.primary.codes.iter().copied());
    let all;
    let codes = if let Some(preview) = preview {
        preview
    } else {
        all = wanted.iter().copied().collect::<Vec<_>>();
        &all
    };
    let selected = select_codes(&resolved, &wanted, codes, imported);
    let metrics = if imported {
        resolved.original.metrics
    } else {
        resolved.primary.metrics
    };
    let fixed_advance = if fixed_digits {
        digit_width(&resolved, metrics.nominal)?
    } else {
        0.0
    };
    let same = same_possible && selected.values().all(|v| matches!(v, FromFace::Primary));
    let mut output = Composed {
        resolved,
        selected,
        required_count,
        origins: IndexMap::new(),
        metrics,
        same,
        scale,
        fixed_advance,
        primary_source: rule.choice.source.label(),
    };
    output.count_origins(codes);
    Ok(output)
}

fn can_reuse_primary(
    resolved: &Resolved,
    required: &IndexSet<u16>,
    scale: FontScaleConfig,
    imported: bool,
    preview: Option<&[u16]>,
) -> bool {
    preview.is_none()
        && !imported
        && scale == FontScaleConfig::default()
        && resolved.primary.raw().is_some()
        && required.iter().all(|&code| resolved.primary.mapped(code))
}

fn select_codes(
    resolved: &Resolved,
    wanted: &IndexSet<u16>,
    codes: &[u16],
    imported: bool,
) -> BTreeMap<u16, FromFace> {
    codes
        .iter()
        .filter(|code| wanted.contains(*code))
        .filter_map(|&code| choose(resolved, code, imported).map(|source| (code, source)))
        .collect()
}

fn check_coverage(
    resolved: &Resolved,
    required: &IndexSet<u16>,
    imported: bool,
    position: &str,
    lang: &str,
) -> Result<()> {
    let missing: Vec<_> = required
        .iter()
        .filter(|&&code| choose(resolved, code, imported).is_none())
        .take(20)
        .map(|code| format!("U+{code:X}"))
        .collect();
    if !missing.is_empty() {
        return Err(invalid(format!(
            "{position}/{lang} 缺少必需字形 {}",
            missing.join(", ")
        )));
    }
    Ok(())
}

/// Every alias is now shared across full-text UI surfaces (e.g. `$gtaCash` renders mission
/// banners as well as cash amounts), so every group preserves full language glyph coverage.
fn requirements(faces: &Resolved, lang: &str, imported: bool) -> IndexSet<u16> {
    let mut required = IndexSet::new();
    required.extend(
        faces
            .original
            .codes
            .iter()
            .copied()
            .filter(|&code| faces.original.visible(code)),
    );
    let sample = PLATFORM_SAMPLES
        .iter()
        .find(|(platform, _)| *platform == lang)
        .map_or("", |(_, sample)| sample.trim_end_matches(" 0123456789"));
    required.extend(sample.encode_utf16());
    required.extend(" ABC abc 0123456789?!.,-".encode_utf16());
    if imported {
        required.extend(
            faces
                .donor
                .codes
                .iter()
                .copied()
                .filter(|&code| faces.donor.visible(code)),
        );
    }
    required
}

fn choose(faces: &Resolved, code: u16, imported: bool) -> Option<FromFace> {
    let preserve = imported && blank_allowed(code) && !whitespace(code);
    if !preserve && faces.primary.visible(code) {
        Some(FromFace::Primary)
    } else if faces.original.visible(code) {
        Some(FromFace::Original)
    } else if faces.donor.visible(code) {
        Some(FromFace::Donor)
    } else if preserve && faces.primary.visible(code) {
        Some(FromFace::Primary)
    } else {
        None
    }
}

fn digit_width(faces: &Resolved, nominal: u16) -> Result<f64> {
    let mut width = f64::NEG_INFINITY;
    for code in DIGITS.encode_utf16() {
        let face = if faces.primary.visible(code) {
            &faces.primary
        } else if faces.original.visible(code) {
            &faces.original
        } else {
            &faces.donor
        };
        width = width.max(
            f64::from(face.advance(code)?) * f64::from(nominal) / f64::from(face.metrics.nominal),
        );
    }
    Ok(width)
}

type OutlineKey = (usize, u32, u64, u64, i32);

#[derive(Default)]
pub(super) struct OutlineCache(HashMap<OutlineKey, Arc<[u8]>>);

impl OutlineCache {
    fn get(&mut self, face: &Face, code: u16, transform: GlyphTransform) -> Result<Arc<[u8]>> {
        let key = (
            std::ptr::from_ref(face) as usize,
            face.outline_key(code),
            transform.units.to_bits(),
            transform.scale.to_bits(),
            if transform.is_identity() {
                0
            } else {
                transform.pivot
            },
        );
        match self.0.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => Ok(Arc::clone(entry.get())),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let bytes = face.outline(code, transform)?.encode_compact()?;
                Ok(Arc::clone(entry.insert(bytes.into())))
            }
        }
    }
}
