use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::{
    avm1,
    gfx::{EditText, Movie},
};
use serde::Deserialize;

use super::{HUD, Imports, exactly_one, field, first_pool, occurrences, pool_index, swapped_f64};

pub(super) struct HudPatch;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Config {
    /// HUD 帮助文本实例使用的键。
    help_key: Option<String>,
    /// 要修改的帮助文本实例字段。
    help_fields: Option<serde_json::Value>,
    /// 新字体槽的名称。
    slot_name: Option<String>,
    /// 要改写的字体槽索引。
    slot_index: Option<f64>,
    #[serde(default)]
    /// 为真时使用普通帮助图标。
    normal_help_icons: bool,
}

impl Op for HudPatch {
    const NAME: &'static str = "hudPatch";
    const SUMMARY: &'static str = "应用 HUD 字体和文本补丁";
    const EXAMPLE: &'static str = r#"{"normalHelpIcons":true}"#;
    const PHASE: Phase = Phase::HudPatch;
    type Config = Config;

    fn apply(config: &Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cx.is_changed(HUD)? {
            return Err(Error::Invalid("hudPatch: hud.gfx 已被替换".into()));
        }
        let mut movie = Movie::parse(&cx.read(HUD)?)?;
        if let Some(key) = &config.help_key {
            let fields = config
                .help_fields
                .as_ref()
                .ok_or_else(|| Error::Invalid("hudPatch 缺少 helpFields".into()))?;
            help_key(&mut movie, key.as_bytes(), fields)?;
        }
        if let Some(slot) = &config.slot_name {
            rank_colour(&mut movie, slot, config.slot_index.unwrap_or(f64::NAN))?;
        }
        if config.normal_help_icons {
            normal_help_icons(&mut movie)?;
        }
        cx.edit(HUD, movie.encode()?)
    }
}

fn help_key(movie: &mut Movie, key: &[u8], fields: &serde_json::Value) -> Result<()> {
    let mut max_id = 0;
    let mut font = Vec::new();
    for (i, tag) in movie.tags.iter().enumerate() {
        if defines_character(tag.code) {
            max_id = max_id.max(
                tag.character_id()
                    .ok_or(rage::gfx::Error::Truncated("角色 ID"))?,
            );
        }
        if matches!(tag.code, 57 | 71) {
            let imports = Imports::parse(tag)?;
            for (id, name) in imports.items {
                max_id = max_id.max(id);
                if name == b"$Font2" {
                    font.push((i, id, imports.url.clone(), imports.reserved.clone()));
                }
            }
        }
    }
    let (index, old_id, url, reserved) = exactly_one(font.into_iter(), "$Font2 导入")?;
    let id = max_id
        .checked_add(1)
        .ok_or(rage::gfx::Error::Limit("角色 ID"))?;
    rebind_help_fields(movie, fields, old_id, id)?;
    movie
        .tags
        .insert(index + 1, Imports::single(url, reserved, id, key).tag()?);
    Ok(())
}

fn defines_character(code: u16) -> bool {
    const CHARACTER_TAGS: &[u16] = &[
        2, 22, 32, 67, 83, 37, 39, 10, 48, 75, 11, 33, 46, 84, 60, 6, 20, 21, 35, 36, 90, 34, 7,
        13, 62, 73, 88, 91,
    ];
    CHARACTER_TAGS.contains(&code)
}

fn rebind_help_fields(
    movie: &mut Movie,
    fields: &serde_json::Value,
    old_id: u16,
    id: u16,
) -> Result<()> {
    let values = fields
        .as_array()
        .map_or(std::slice::from_ref(fields), Vec::as_slice);
    for value in values {
        let text = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned);
        for item in text.split(',') {
            let field_id = item
                .trim()
                .parse()
                .map_err(|_| Error::Invalid(format!("无效的 helpFields 项 {item}")))?;
            let tag = field(movie, field_id)?;
            if EditText::parse(&tag.body)?.font != Some(old_id) {
                return Err(Error::Invalid(format!(
                    "DefineEditText {field_id} 未使用 $Font2"
                )));
            }
            EditText::set_font(&mut tag.body, id)?;
        }
    }
    Ok(())
}

fn rank_colour(movie: &mut Movie, value: &str, index: f64) -> Result<()> {
    let mut candidates = Vec::new();
    for (i, tag) in movie.tags.iter().enumerate() {
        let pool = first_pool(tag)?;
        if pool.contains(&b"rankColour".as_slice()) && pool.contains(&b"SET_COLOUR".as_slice()) {
            candidates.push(i);
        }
    }
    let tag = &mut movie.tags[exactly_one(candidates.into_iter(), "rankColour DoInitAction")?];
    let mut pool = first_pool(tag)?
        .into_iter()
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    let key = pool_index(
        &pool.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        b"SET_COLOUR",
    )?;
    let needle = [0x96, 4, 0, 4, 2, 8, key];
    let at = exactly_one(occurrences(&tag.body, &needle), "SET_COLOUR 定义")?;
    let old = [
        0x96, 0x0b, 0, 4, 5, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0x4e, 0x87, 1, 0, 4, 0x17, 0x96,
    ];
    let anchor = occurrences(&tag.body[at..], &old)
        .next()
        .filter(|&n| n <= 64)
        .ok_or_else(|| Error::Invalid("找不到 SET_COLOUR 参数".into()))?
        + at;
    let new = [
        [0x96, 0x0b, 0, 6].as_slice(),
        &swapped_f64(index),
        &[4, 5, 0x17],
    ]
    .concat();
    tag.body[anchor..anchor + new.len()].copy_from_slice(&new);
    let name = pool
        .iter_mut()
        .find(|item| item.as_slice() == b"HUD_COLOUR_FREEMODE")
        .ok_or_else(|| Error::Invalid("rankColour 常量池缺少 HUD_COLOUR_FREEMODE".into()))?;
    *name = value.as_bytes().into();
    if !tag.long {
        return Err(Error::Invalid("rankColour 标签需要长格式".into()));
    }
    let pool_end = 5 + usize::from(u16::from_le_bytes([tag.body[3], tag.body[4]]));
    tag.body.splice(2..pool_end, avm1::encode_pool(&pool)?);
    Ok(())
}

fn normal_help_icons(movie: &mut Movie) -> Result<()> {
    for size in [14.4, 2.65] {
        let pattern = [
            [0x9d, 2, 0, 0x11, 0, 0x96, 9, 0, 6].as_slice(),
            &swapped_f64(size),
        ]
        .concat();
        let (index, at) = exactly_one(
            movie.tags.iter().enumerate().flat_map(|(index, tag)| {
                occurrences(&tag.body, &pattern).map(move |at| (index, at))
            }),
            "NEEDS_BIGGER 分支",
        )?;
        movie.tags[index].body[at + 3..at + 5].fill(0);
    }
    let mut candidates = Vec::new();
    for (index, tag) in movie.tags.iter().enumerate() {
        let pool = first_pool(tag)?;
        if let (Ok(big), Ok(normal)) = (
            pool_index(&pool, b"HUD_HELP_TEXT_BIG"),
            pool_index(&pool, b"HUD_HELP_TEXT"),
        ) {
            let pattern = [0x96, 2, 0, 8, big, 0x87, 1, 0];
            candidates.extend(occurrences(&tag.body, &pattern).map(|at| (index, at + 4, normal)));
        }
    }
    let (index, at, normal) = exactly_one(candidates.into_iter(), "HUD_HELP_TEXT_BIG 模板选择")?;
    movie.tags[index].body[at] = normal;
    Ok(())
}
