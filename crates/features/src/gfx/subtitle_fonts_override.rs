use std::path::{Path, PathBuf};

use engine::ops::{Ctx, Op, Phase, Result};

pub(super) struct SubtitleFontsOverride;

impl Op for SubtitleFontsOverride {
    const NAME: &'static str = "subtitleFontsOverride";
    const SUMMARY: &'static str = "替换 subtitleFonts 所用的字体文件，要和它一起用";
    const EXAMPLE: &'static str = r#""kit:data/subtitle-faces.gfx""#;
    const PHASE: Phase = Phase::SubtitleOverride;
    type Config = PathBuf;

    fn apply(_: &PathBuf, _: &mut Ctx<'_, '_>) -> Result<()> {
        Ok(())
    }
}

pub(super) fn source<'a>(primary: &'a Path, cx: &'a Ctx<'_, '_>) -> &'a Path {
    cx.config(SubtitleFontsOverride::NAME)
        .and_then(serde_json::Value::as_str)
        .map_or(primary, Path::new)
}
