use std::collections::BTreeSet;

use indexmap::IndexMap;
use rage::gfx::{COMPACT_FONT, Movie, Tag};
use regex::Regex;

use super::{Result, invalid};

pub(super) struct AssetTable {
    prefix: Vec<u8>,
    pub items: Vec<(u16, Vec<u8>)>,
}

impl AssetTable {
    pub fn parse(tag: &Tag) -> Result<Self> {
        let prefix_len = if tag.code == 56 {
            0
        } else {
            let url_end = tag
                .body
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(|| invalid("GFX 导入 URL 截断"))?;
            url_end + if tag.code == 71 { 3 } else { 1 }
        };
        let (prefix, mut body) = tag
            .body
            .split_at_checked(prefix_len)
            .ok_or_else(|| invalid("GFX 资产表截断"))?;
        let count = take_id(&mut body)?;
        let mut items = Vec::new();
        for _ in 0..count {
            let id = take_id(&mut body)?;
            let end = body
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(|| invalid("GFX 资产名截断"))?;
            items.push((id, body[..end].to_vec()));
            body = &body[end + 1..];
        }
        if !body.is_empty() {
            return Err(invalid("GFX 资产表含多余数据"));
        }
        Ok(Self {
            prefix: prefix.into(),
            items,
        })
    }

    fn encode(self) -> Result<Vec<u8>> {
        let mut data = self.prefix;
        let count = u16::try_from(self.items.len()).map_err(|_| invalid("GFX 资产数量超出范围"))?;
        data.extend(count.to_le_bytes());
        for (id, name) in self.items {
            data.extend(id.to_le_bytes());
            data.extend(name);
            data.push(0);
        }
        Ok(data)
    }
}

fn take_id(body: &mut &[u8]) -> Result<u16> {
    let (head, tail) = body
        .split_first_chunk::<2>()
        .ok_or_else(|| invalid("GFX 资产表截断"))?;
    *body = tail;
    Ok(u16::from_le_bytes(*head))
}

pub(super) fn allocator(movie: &Movie) -> Result<impl FnMut() -> Result<u16> + use<>> {
    const DEFINITIONS: &[u16] = &[
        2,
        6,
        7,
        10,
        11,
        14,
        20,
        21,
        22,
        32,
        33,
        34,
        35,
        36,
        37,
        39,
        46,
        48,
        60,
        62,
        67,
        73,
        75,
        83,
        84,
        87,
        90,
        91,
        COMPACT_FONT,
    ];
    let mut used = BTreeSet::from([0, u16::MAX]);
    for tag in &movie.tags {
        if DEFINITIONS.contains(&tag.code) {
            used.insert(
                tag.character_id()
                    .ok_or_else(|| invalid("GFX 角色 ID 截断"))?,
            );
        }
        if matches!(tag.code, 56 | 57 | 71) {
            used.extend(AssetTable::parse(tag)?.items.into_iter().map(|(id, _)| id));
        }
    }
    let mut next = 4096;
    Ok(move || {
        while next < u16::MAX && used.contains(&next) {
            next += 1;
        }
        if next == u16::MAX {
            return Err(invalid("GFX 角色 ID 已用尽"));
        }
        let id = next;
        next += 1;
        Ok(id)
    })
}

/// Inserts generated compact fonts into a platform library and retargets any
/// pre-existing ExportAssets entries whose alias was updated, without adding new aliases.
pub(super) fn install_fonts(
    movie: &mut Movie,
    fonts: Vec<Tag>,
    aliases: &IndexMap<&'static str, u16>,
) -> Result<Vec<u8>> {
    for tag in movie.tags.iter_mut().filter(|tag| tag.code == 56) {
        let mut table = AssetTable::parse(tag)?;
        let mut changed = false;
        for (id, name) in &mut table.items {
            if let Ok(key) = std::str::from_utf8(name)
                && let Some(&new_id) = aliases.get(key)
                && *id != new_id
            {
                *id = new_id;
                changed = true;
            }
        }
        if changed {
            *tag = Tag::new(56, table.encode()?);
        }
    }
    let insert = movie
        .tags
        .iter()
        .position(|tag| matches!(tag.code, 56 | 1 | 0))
        .ok_or_else(|| invalid("字库缺少 Export、ShowFrame 或 End 标签"))?;
    movie.tags.splice(insert..insert, fonts);
    Ok(movie.encode_with(false)?)
}

pub(super) fn replace_mapping(
    xml: &mut String,
    lang: &str,
    alias: &str,
    name: &str,
    bold: u8,
) -> Result<()> {
    let re = Regex::new(&format!(
        r#"(<{}\s+name="{}"\s+mapping=")[^"]*("\s+bold=")(\d)"#,
        regex::escape(lang),
        regex::escape(alias)
    ))
    .map_err(|_| invalid("字体映射表达式无效"))?;
    let captures = re
        .captures(xml)
        .ok_or_else(|| invalid(format!("找不到字体映射：{lang}/{alias}")))?;
    let whole = captures
        .get(0)
        .ok_or_else(|| invalid("字体映射表达式无效"))?;
    let range = whole.range();
    let replacement = format!("{}{name}{}{bold}", &captures[1], &captures[2]);
    xml.replace_range(range, &replacement);
    Ok(())
}
