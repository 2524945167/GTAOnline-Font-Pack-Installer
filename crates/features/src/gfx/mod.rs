mod edit_text_font;
mod font_library;
mod hud_patch;
mod landing_menu;
mod player_list_colour;
mod player_list_gta6_rank;
mod subtitle_fonts;
mod subtitle_fonts_override;
mod web_text;

use engine::ops::{Error, Result};
use rage::{
    avm1,
    gfx::{DEFINE_EDIT_TEXT, Movie, Tag},
};

const HUD: &str = "update.rpf/x64/data/cdimages/scaleform_generic.rpf/hud.gfx";
const CARD: &str = "update.rpf/x64/data/cdimages/scaleform_generic.rpf/mp_mm_card_freemode.gfx";

pub(crate) const REGISTRY: engine::ops::Registry = engine::register_ops![
    edit_text_font::EditTextFont,
    font_library::FontLibrary,
    hud_patch::HudPatch,
    landing_menu::LandingMenu,
    player_list_colour::PlayerListColour,
    player_list_gta6_rank::PlayerListGta6Rank,
    subtitle_fonts::SubtitleFonts,
    subtitle_fonts_override::SubtitleFontsOverride,
    web_text::WebText,
];

fn field(movie: &mut Movie, id: u16) -> Result<&mut Tag> {
    movie
        .tags
        .iter_mut()
        .find(|tag| tag.code == DEFINE_EDIT_TEXT && tag.character_id() == Some(id))
        .ok_or_else(|| Error::Invalid(format!("找不到 DefineEditText {id}")))
}

fn first_pool(tag: &Tag) -> Result<Vec<&[u8]>> {
    if tag.code != 59 || tag.body.get(2) != Some(&avm1::POOL) {
        return Ok(Vec::new());
    }
    let len = tag
        .body
        .get(3..5)
        .and_then(|b| b.first_chunk().copied())
        .map(u16::from_le_bytes)
        .ok_or(avm1::Error::Truncated(3))?;
    Ok(avm1::constant_pool(
        tag.body
            .get(5..5 + usize::from(len))
            .ok_or(avm1::Error::Truncated(5))?,
    )?)
}

struct Imports {
    url: Vec<u8>,
    reserved: Vec<u8>,
    items: Vec<(u16, Vec<u8>)>,
    trailing: Vec<u8>,
}

impl Imports {
    fn parse(tag: &Tag) -> Result<Self> {
        let mut body = tag.body.as_slice();
        let url = take_cstr(&mut body)?.to_vec();
        let reserved = if tag.code == 71 {
            take(&mut body, 2)?.to_vec()
        } else {
            Vec::new()
        };
        let count = read_u16(&mut body)?;
        let mut items = Vec::new();
        for _ in 0..count {
            items.push((read_u16(&mut body)?, take_cstr(&mut body)?.to_vec()));
        }
        Ok(Self {
            url,
            reserved,
            items,
            trailing: body.into(),
        })
    }

    fn single(url: Vec<u8>, reserved: Vec<u8>, id: u16, name: &[u8]) -> Self {
        Self {
            url,
            reserved,
            items: vec![(id, name.into())],
            trailing: Vec::new(),
        }
    }

    fn tag(self) -> Result<Tag> {
        let mut body = self.url;
        body.push(0);
        body.extend(self.reserved);
        let count =
            u16::try_from(self.items.len()).map_err(|_| rage::gfx::Error::Limit("导入项数量"))?;
        body.extend(count.to_le_bytes());
        for (id, name) in self.items {
            if name.contains(&0) {
                return Err(rage::gfx::Error::Format("导入名称包含 NUL").into());
            }
            body.extend(id.to_le_bytes());
            body.extend(name);
            body.push(0);
        }
        body.extend(self.trailing);
        Ok(Tag::new(71, body))
    }
}

fn take<'a>(data: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let (head, tail) = data
        .split_at_checked(len)
        .ok_or(rage::gfx::Error::Truncated("数据字段"))?;
    *data = tail;
    Ok(head)
}

fn read_u16(data: &mut &[u8]) -> Result<u16> {
    let bytes = take(data, 2)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn take_cstr<'a>(data: &mut &'a [u8]) -> Result<&'a [u8]> {
    let end = data
        .iter()
        .position(|&b| b == 0)
        .ok_or(rage::gfx::Error::Truncated("字符串"))?;
    Ok(&take(data, end + 1)?[..end])
}

fn swapped_f64(value: f64) -> [u8; 8] {
    let mut bytes = value.to_le_bytes();
    bytes.rotate_left(4);
    bytes
}

fn occurrences<'a>(data: &'a [u8], pattern: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    data.windows(pattern.len())
        .enumerate()
        .filter_map(move |(i, bytes)| (bytes == pattern).then_some(i))
}

fn exactly_one<T>(mut values: impl Iterator<Item = T>, name: &str) -> Result<T> {
    let first = values.next().filter(|_| values.next().is_none());
    first.ok_or_else(|| Error::Invalid(format!("{name} 必须唯一")))
}

fn pool_index(pool: &[&[u8]], key: &[u8]) -> Result<u8> {
    pool.iter()
        .position(|&value| value == key)
        .and_then(|index| u8::try_from(index).ok())
        .ok_or_else(|| {
            Error::Invalid(format!(
                "找不到 8 位常量索引 {}",
                String::from_utf8_lossy(key)
            ))
        })
}
