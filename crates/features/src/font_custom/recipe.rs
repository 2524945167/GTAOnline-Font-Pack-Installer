use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::{
    Result,
    catalog::{POSITIONS, Position},
    invalid,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Vanilla,
    Classic,
    Gta6,
    Import,
}

impl Source {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Classic => "classic",
            Self::Gta6 => "gta6",
            Self::Import => "import",
        }
    }

    pub(super) fn kit(self) -> Option<&'static str> {
        match self {
            Self::Classic => Some("base"),
            Self::Gta6 => Some("base-gta6"),
            Self::Vanilla | Self::Import => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Choice {
    pub source: Source,
    #[serde(
        default,
        deserialize_with = "present_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub font_id: Option<String>,
}

pub(super) fn present_id<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(input).map(Some)
}

impl Choice {
    pub(super) fn validate(&self) -> Result<()> {
        match (self.source, &self.font_id) {
            (Source::Import, Some(id)) => {
                font_hash(id)?;
                Ok(())
            }
            (Source::Import, None) | (_, Some(_)) => Err(invalid("字体来源或 fontId 无效")),
            (_, None) => Ok(()),
        }
    }
}

pub(super) fn font_hash(id: &str) -> Result<&str> {
    id.strip_prefix("sha256:")
        .filter(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
        })
        .ok_or_else(|| invalid("字体 ID 无效。"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Recipe {
    pub schema_version: u8,
    pub positions: IndexMap<String, Choice>,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            schema_version: 1,
            positions: IndexMap::new(),
        }
    }
}

pub fn validate_recipe(recipe: &Recipe) -> Result<()> {
    if recipe.schema_version != 1 {
        return Err(invalid("font_custom 版本无效"));
    }
    for (id, choice) in &recipe.positions {
        position(id)?;
        choice.validate()?;
    }
    Ok(())
}

pub(super) fn position(id: &str) -> Result<&'static Position> {
    POSITIONS
        .iter()
        .find(|p| p.id == id || p.legacy_ids.contains(&id))
        .ok_or_else(|| invalid(format!("未知字体位置：{id}")))
}

static VANILLA: Choice = Choice {
    source: Source::Vanilla,
    font_id: None,
};

impl Recipe {
    /// Resolves a group's choice, accepting legacy position IDs by picking the
    /// first non-vanilla source in `[group.id, ...group.legacy_ids]`.
    pub fn choice(&self, id: &str) -> &Choice {
        let Some(pos) = POSITIONS.iter().find(|p| p.id == id) else {
            return self.positions.get(id).unwrap_or(&VANILLA);
        };
        std::iter::once(pos.id)
            .chain(pos.legacy_ids.iter().copied())
            .filter_map(|key| self.positions.get(key))
            .find(|choice| choice.source != Source::Vanilla)
            .unwrap_or(&VANILLA)
    }

    /// Maps legacy position keys onto the current alias-based groups.
    pub fn normalized(&self) -> Self {
        let mut positions = IndexMap::new();
        for pos in POSITIONS {
            let choice = self.choice(pos.id);
            if choice.source != Source::Vanilla {
                positions.insert(pos.id.to_owned(), choice.clone());
            }
        }
        Self {
            schema_version: self.schema_version,
            positions,
        }
    }

    pub(super) fn dependencies(&self) -> Vec<&'static str> {
        let mut deps = Vec::new();
        for pos in POSITIONS {
            if let Some(kit) = self.choice(pos.id).source.kit()
                && !deps.contains(&kit)
            {
                deps.push(kit);
            }
        }
        deps.sort_unstable();
        deps
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SizeOptions {
    pub body_font_percent: u32,
    pub en_font_percent: u32,
    pub bilingual_subtitles: bool,
}

impl Default for SizeOptions {
    fn default() -> Self {
        Self {
            body_font_percent: 100,
            en_font_percent: 100,
            bilingual_subtitles: false,
        }
    }
}

impl SizeOptions {
    pub(super) fn scale(self) -> Result<fontkit::FontScaleConfig> {
        Ok(fontkit::FontScaleConfig::new(
            self.body_font_percent,
            self.en_font_percent,
        )?)
    }
}

pub(super) struct Assignment<'a> {
    pub position: &'static Position,
    pub choice: &'a Choice,
    pub alias: &'static str,
}

pub(super) fn assignments(recipe: &Recipe, sizes: SizeOptions) -> Vec<Assignment<'_>> {
    let scaled = sizes.body_font_percent != 100 || sizes.en_font_percent != 100;
    let mut result = Vec::new();
    for position in POSITIONS {
        let choice = recipe.choice(position.id);
        if choice.source == Source::Vanilla && !scaled {
            continue;
        }
        for &alias in position.aliases {
            result.push(Assignment {
                position,
                choice,
                alias,
            });
        }
    }
    result
}
