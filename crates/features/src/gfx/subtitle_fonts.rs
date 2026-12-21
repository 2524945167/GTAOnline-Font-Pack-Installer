use std::path::PathBuf;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::{
    avm1::{self, Edit},
    gfx::{COMPACT_FONT, CompactFont, EditText, Movie, Tag},
};

use super::{
    HUD, exactly_one, field, first_pool, occurrences, pool_index, subtitle_fonts_override,
};

pub(super) struct SubtitleFonts;
const FONTS: [(&[u8], &[u8], u16); 2] = [
    (b"$Sans2", b"RcSans", 16300),
    (b"$Sans2_cond", b"RcSans_cond", 16301),
];

impl Op for SubtitleFonts {
    const NAME: &'static str = "subtitleFonts";
    const SUMMARY: &'static str = "修改字幕字体映射";
    const EXAMPLE: &'static str = r#""kit:data/subtitle-faces.gfx""#;
    const PHASE: Phase = Phase::SubtitleFonts;
    type Config = PathBuf;

    fn apply(config: &PathBuf, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let source = cx.kit_file(subtitle_fonts_override::source(config, cx))?;
        let mut hud = Movie::parse(&cx.read(HUD)?)?;
        let fonts = embedded(&hud, &Movie::parse(&source)?, cx.font_sizes())?;
        let text = field(&mut hud, 568)?;
        let parsed = EditText::parse(&text.body)?;
        if parsed.font != Some(163) || parsed.flags & 1 == 0 {
            return Err(Error::Invalid(
                "双语字幕：HUD 字段 568 的字体或标志无效".into(),
            ));
        }
        EditText::set_font(&mut text.body, FONTS[0].2)?;
        text.long = true;
        let index = hud
            .tags
            .iter()
            .position(|tag| tag.code == 37 && tag.character_id() == Some(568))
            .ok_or_else(|| Error::Invalid("双语字幕：找不到 HUD 字段 568".into()))?;
        hud.tags.splice(index..index, fonts);
        let script = hud
            .tags
            .iter_mut()
            .find(|tag| tag.code == 59 && tag.character_id() == Some(749))
            .ok_or_else(|| Error::Invalid("双语字幕：找不到 HUD 脚本 749".into()))?;
        patch_script(script)?;
        cx.edit(HUD, hud.encode_with(true)?)
    }
}

fn embedded(hud: &Movie, donor: &Movie, sizes: (u32, u32)) -> Result<Vec<Tag>> {
    let fonts = donor
        .tags
        .iter()
        .filter(|tag| tag.code == COMPACT_FONT)
        .map(|tag| CompactFont::parse(&tag.body))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (source, alias, id) in FONTS {
        let font = fonts
            .iter()
            .find(|font| font.name() == source && font.glyphs().len() >= 1000)
            .filter(|_| !hud.tags.iter().any(|tag| tag.character_id() == Some(id)))
            .ok_or_else(|| {
                Error::Invalid(format!(
                    "双语字幕：缺少或冲突的字体 {}",
                    String::from_utf8_lossy(source)
                ))
            })?;
        let scaled = font.scale(|c| glyph_percent(c, sizes))?;
        let font = if let Some(ref bytes) = scaled {
            CompactFont::parse(bytes)?.encode_as(id, alias)?
        } else {
            font.encode_as(id, alias)?
        };
        out.push(Tag::new(COMPACT_FONT, font));
    }
    Ok(out)
}

pub(super) fn glyph_percent(code: u16, (body, english): (u32, u32)) -> u32 {
    match code {
        0x00b5
        | 0x3000..=0x303f
        | 0x3040..=0x30ff
        | 0x3130..=0x318f
        | 0x3400..=0x9fff
        | 0xac00..=0xd7af
        | 0xf900..=0xfaff
        | 0xff01..=0xff60 => body,
        0x20..=0x7e | 0x00a0 | 0x00c0..=0x024f | 0x1e00..=0x1eff => english,
        _ => 100,
    }
}

fn patch_script(script: &mut Tag) -> Result<()> {
    let mut pool = first_pool(script)?;
    let cond = pool_index(&pool, b"<FONT FACE='$Font2_cond' SIZE='")?;
    let end = pool_index(&pool, b"'>")?;
    let main = pool_index(&pool, b"<FONT FACE='$Font2' SIZE='")?;
    if pool.len() > 253 {
        return Err(avm1::Error::Limit.into());
    }
    let new_cond = pool.len() as u8;
    pool.extend([
        b"<FONT FACE='RcSans_cond' SIZE='".as_slice(),
        b"<FONT FACE='RcSans' SIZE='",
    ]);
    let new_pool = avm1::encode_pool(&pool)?;
    let code = &script.body[2..];
    let old_pool = 3 + usize::from(u16::from_le_bytes([code[1], code[2]]));
    let pair = |cond, main| {
        [
            0x96, 4, 0, 8, cond, 4, 6, 0x47, 0x96, 2, 0, 8, end, 0x47, 0x87, 1, 0, 4, 0x17, 0x96,
            4, 0, 8, main, 4, 8, 0x47, 0x96, 2, 0, 8, end, 0x47, 0x87, 1, 0, 5, 0x17,
        ]
    };
    let old = pair(cond, main);
    let new = pair(new_cond, new_cond + 1);
    let at = old_pool
        + exactly_one(
            occurrences(&code[old_pool..], &old),
            "parseForGamerTag 指令块",
        )?;
    let cmp = [0x96, 7, 0, 7, 20, 0, 0, 0, 4, 8, 0x48];
    let branch = avm1::encode_action(avm1::IF, &(old.len() as i16 + 5).to_le_bytes())?;
    let jump = avm1::encode_action(avm1::JUMP, &(new.len() as i16).to_le_bytes())?;
    let replacement = [cmp.as_slice(), &branch, &old, &jump, &new].concat();
    let code = avm1::relocate(
        code,
        &[
            Edit {
                offset: 0,
                delete: old_pool,
                insert: new_pool,
            },
            Edit {
                offset: at,
                delete: old.len(),
                insert: replacement,
            },
        ],
    )?;
    script.body.truncate(2);
    script.body.extend(code);
    script.long = true;
    Ok(())
}
