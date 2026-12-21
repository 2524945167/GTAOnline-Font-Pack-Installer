//! Custom color appending to `carcols_gen9.meta` (`appendTrafficColors191`).

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use engine::{
    kit::CustomVehicleColor,
    ops::{Error, Result},
};
use rage::text;
use regex::Regex;
use serde::Deserialize;

static SECTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)(<Colors>)(.*?)([ \t]*</Colors>)").unwrap_or_else(|_| unreachable!())
});
static ITEM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<Item>(.*?)</Item>").unwrap_or_else(|_| unreachable!()));

#[derive(Deserialize)]
pub struct ColorStock {
    pub types: HashMap<String, u32>,
    pub colors: Vec<StockRow>,
    pub gen9: Vec<u32>,
}

#[derive(Clone, Deserialize)]
pub struct StockRow(pub u32, pub u32, pub String, pub String, pub u32, pub u32);

#[derive(Clone, Eq, Hash, PartialEq)]
struct ColorKey(u32, u32, String, String, u32, u32, String);

/// Appends referenced custom colors to `carcols_gen9.meta`, deriving audio fields from the nearest stock color.
pub fn append_traffic_colors(
    source: &[u8],
    colors: &[CustomVehicleColor],
    stock: &ColorStock,
) -> Result<Vec<u8>> {
    let xml = text::latin1(source);
    let nl = if xml.contains("\r\n") { "\r\n" } else { "\n" };
    let section = SECTION_RE.captures(&xml).ok_or_else(|| {
        Error::Invalid("自定义颜色：carcols_gen9.meta 的原版颜色数量不是 62".into())
    })?;
    let body = section.get(2).map_or("", |m| m.as_str());
    let items: Vec<&str> = ITEM_RE
        .captures_iter(body)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    if items.len() != 62 {
        return Err(Error::Invalid(
            "自定义颜色：carcols_gen9.meta 的原版颜色数量不是 62".into(),
        ));
    }

    let (mut used, originals) = build_stock_tables(&items, stock)?;
    let mut additions = String::new();
    for color in colors {
        additions.push_str(&append_one_color(color, stock, &originals, &mut used, nl)?);
    }

    let full = section.get(0).map_or(0..0, |m| m.range());
    let open = section.get(1).map_or("", |m| m.as_str());
    let close = section.get(3).map_or("", |m| m.as_str());
    let mut next = String::with_capacity(xml.len() + additions.len());
    next.push_str(&xml[..full.start]);
    next.push_str(open);
    next.push_str(body);
    next.push_str(&additions);
    next.push_str(close);
    next.push_str(&xml[full.end..]);
    Ok(text::encode_latin1(&next))
}

fn append_one_color(
    color: &CustomVehicleColor,
    stock: &ColorStock,
    originals: &[StockRow],
    used: &mut HashSet<ColorKey>,
    nl: &str,
) -> Result<String> {
    let material = *stock
        .types
        .get(&color.color_type)
        .ok_or_else(|| Error::Invalid(format!("自定义颜色：{} 的质感类型无效", color.id)))?;
    let rgb_val = u32::from_str_radix(&color.rgb[1..], 16)
        .map_err(|_| Error::Invalid(format!("自定义颜色：{} 的 RGB 必须是 #RRGGBB", color.id)))?;
    let requested = 0xff00_0000 | rgb_val;
    let nearest = find_nearest(originals, requested)?;
    let mut rgba = requested;
    let mut delta = 1u32;
    loop {
        let key = ColorKey(
            rgba,
            material,
            nearest.2.clone(),
            nearest.3.clone(),
            nearest.4,
            nearest.5,
            String::new(),
        );
        if used.insert(key) {
            break;
        }
        rgba = requested ^ delta;
        delta += 1;
    }
    Ok(format_color_item(color, rgba, material, nearest, nl))
}

fn build_stock_tables(
    items: &[&str],
    stock: &ColorStock,
) -> Result<(HashSet<ColorKey>, Vec<StockRow>)> {
    let mut used = HashSet::with_capacity(stock.colors.len() + items.len());
    let mut originals = stock.colors.clone();
    for row in &stock.colors {
        used.insert(ColorKey(
            row.0,
            row.1,
            row.2.clone(),
            row.3.clone(),
            row.4,
            row.5,
            String::new(),
        ));
    }
    for (i, item) in items.iter().enumerate() {
        let color_val = extract_attr_u32(item, "color")?;
        let metallic = extract_tag_text(item, "metallicID");
        let suffix = metallic.rsplit('_').next().unwrap_or("normal");
        let material = if suffix == "normal" {
            0
        } else {
            suffix.parse::<u32>().unwrap_or(0)
        };
        let audio_color = extract_tag_text(item, "audioColor");
        let audio_prefix = extract_tag_text(item, "audioPrefix");
        let audio_color_hash = extract_attr_u32(item, "audioColorHash")?;
        let audio_prefix_hash = extract_attr_u32(item, "audioPrefixHash")?;
        let ramp = extract_tag_text(item, "rampTextureName");

        used.insert(ColorKey(
            color_val,
            material,
            audio_color.clone(),
            audio_prefix.clone(),
            audio_color_hash,
            audio_prefix_hash,
            ramp,
        ));
        let gen9_rgb = *stock
            .gen9
            .get(i)
            .ok_or_else(|| Error::Invalid("自定义颜色：color-stock.json 缺少 gen9 颜色".into()))?;
        originals.push(StockRow(
            gen9_rgb,
            material,
            audio_color,
            audio_prefix,
            audio_color_hash,
            audio_prefix_hash,
        ));
    }
    Ok((used, originals))
}

fn find_nearest(originals: &[StockRow], requested: u32) -> Result<&StockRow> {
    let mut iter = originals.iter();
    let Some(mut best) = iter.next() else {
        return Err(Error::Invalid("自定义颜色：color-stock.json 为空".into()));
    };
    let mut best_dist = rgb_distance(requested, best.0);
    for row in iter {
        let dist = rgb_distance(requested, row.0);
        if dist < best_dist {
            best = row;
            best_dist = dist;
        }
    }
    Ok(best)
}

fn rgb_distance(a: u32, b: u32) -> u64 {
    [16, 8, 0]
        .into_iter()
        .map(|shift| {
            let da = i64::from((a >> shift) & 255);
            let db = i64::from((b >> shift) & 255);
            (da - db).unsigned_abs().pow(2)
        })
        .sum()
}

fn format_color_item(
    color: &CustomVehicleColor,
    rgba: u32,
    material: u32,
    nearest: &StockRow,
    nl: &str,
) -> String {
    let hex = format!("0x{rgba:08X}");
    let mat = if material == 0 {
        "normal".to_owned()
    } else {
        material.to_string()
    };
    [
        "    <Item>".to_owned(),
        format!("      <color value=\"{hex}\" />"),
        format!("      <metallicID>EVehicleModelColorMetallic_{mat}</metallicID>"),
        format!("      <audioColor>{}</audioColor>", nearest.2),
        format!("      <audioPrefix>{}</audioPrefix>", nearest.3),
        format!("      <audioColorHash value=\"{}\" />", nearest.4),
        format!("      <audioPrefixHash value=\"{}\" />", nearest.5),
        format!("      <colorName>{}</colorName>", color.id),
        "      <rampTextureName />".to_owned(),
        "    </Item>".to_owned(),
        String::new(),
    ]
    .join(nl)
}

fn extract_tag_text(item: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(start) = item.find(&open) else {
        return String::new();
    };
    let body_start = start + open.len();
    let Some(rel_end) = item[body_start..].find(&close) else {
        return String::new();
    };
    let body = &item[body_start..body_start + rel_end];
    if body.contains('<') {
        return String::new();
    }
    body.trim().to_owned()
}

fn extract_attr_u32(item: &str, tag: &str) -> Result<u32> {
    let needle = format!("<{tag} value=\"");
    let start = item
        .find(&needle)
        .ok_or_else(|| Error::Invalid(format!("自定义颜色：缺少属性 {tag}")))?;
    let val_start = start + needle.len();
    let rel_end = item[val_start..]
        .find('"')
        .ok_or_else(|| Error::Invalid(format!("自定义颜色：属性 {tag} 未闭合")))?;
    let raw = item[val_start..val_start + rel_end].trim();
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16)
    } else {
        raw.parse::<u32>()
    }
    .map_err(|_| Error::Invalid(format!("自定义颜色：属性 {tag} 数值无效：{raw}")))
}
