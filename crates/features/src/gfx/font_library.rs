use std::path::PathBuf;

use engine::ops::{Ctx, Op, Phase, Result};
use indexmap::IndexMap;
use rage::gfx::{COMPACT_FONT, CompactFont, Movie};

use super::subtitle_fonts::glyph_percent;

pub(super) struct FontLibrary;
const SCALED: &[&[u8]] = &[
    b"Chalet-LondonNineteenSixty",
    b"ChaletComprime-CologneSixty",
    b"ChaletLondonNineteenSixtyNumb",
    b"SimpChinese",
    b"MHeiHK-Bold",
    b"MHeiHK",
    b"MotoyaExGothic",
    b"HYRKorean",
    b"GTA6-ArtDeco-Taipei-New",
    b"GTA6-Robin-Bold",
    b"GTA6-Subtract",
];

impl Op for FontLibrary {
    const NAME: &'static str = "replaceFiles";
    const SUMMARY: &'static str = "用组件文件替换归档内已有条目";
    const KEYS: &'static [&'static str] = &["游戏内文件路径"];
    const PHASE: Phase = Phase::FontLibrary;
    type Config = IndexMap<String, PathBuf>;

    fn apply(config: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cx.uses_custom_fonts() {
            return Ok(());
        }
        let sizes = cx.font_sizes();
        for path in config.keys() {
            let name = path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !matches!(
                name.as_str(),
                "font_lib_chinese_pc.gfx"
                    | "font_lib_chinesesimp_pc.gfx"
                    | "font_lib_efigs_pc.gfx"
                    | "font_lib_korean_pc.gfx"
                    | "font_lib_japanese_pc.gfx"
            ) {
                continue;
            }
            let simplify = name == "font_lib_chinesesimp_pc.gfx";
            let scale = sizes != (100, 100);
            let mut movie = Movie::parse(&cx.read(path)?)?;
            let mut kept = Vec::with_capacity(movie.tags.len());
            let mut changed = false;
            for mut tag in std::mem::take(&mut movie.tags) {
                if tag.code == COMPACT_FONT {
                    let blanked = CompactFont::parse(&tag.body)?.blank_spacer();
                    if let Some(bytes) = blanked {
                        tag.body = bytes;
                        changed = true;
                    }
                    let font = CompactFont::parse(&tag.body)?;
                    if simplify && matches!(font.name(), b"$Sans2" | b"$Sans2_cond") {
                        changed = true;
                        continue;
                    }
                    if scale
                        && SCALED.contains(&font.name())
                        && let Some(bytes) = font.scale(|code| glyph_percent(code, sizes))?
                    {
                        tag.body = bytes;
                        tag.long = true;
                        changed = true;
                    }
                }
                kept.push(tag);
            }
            if changed {
                movie.tags = kept;
                cx.edit(path, movie.encode_with(false)?)?;
            }
        }
        Ok(())
    }
}
