//! DLC `carvariations.meta` XML appearance rewriting and plate weight distribution (`styleXml191`, `stylePlates191`).

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

use engine::ops::{Error, Result};
use rage::text;
use regex::{Captures, Regex};

use super::style_pso::ResolvedStyle;

const PLATE_NAMES: [&str; 13] = [
    "Standard White",
    "Yellow Plate",
    "Blue Plate",
    "White Plate 2",
    "Police guv plate",
    "Yankton plate",
    "Plate Mod 01",
    "Plate Mod 02",
    "Plate Mod 03",
    "Plate Mod 04",
    "Plate Mod 05",
    "Plate Mod 06",
    "Plate Mod 07",
];

static ITEM_HEAD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<Item>\s*<modelName>\s*([^<]+?)\s*</modelName>")
        .unwrap_or_else(|_| unreachable!())
});
static END_BOUNDARY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<Item>\s*<modelName>|</variationData>").unwrap_or_else(|_| unreachable!())
});
static COLORS_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<colors\b[^>]*?(?:/>|>.*?</colors>)").unwrap_or_else(|_| unreachable!())
});
static PLATES_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<plateProbabilities\b[^>]*?(?:/>|>.*?</plateProbabilities>)")
        .unwrap_or_else(|_| unreachable!())
});
static LIVERIES_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<liveries\b[^>]*?(?:/>|>.*?</liveries>)").unwrap_or_else(|_| unreachable!())
});
static LIVERY_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(\s*<Item\s+value=")(true|false)("\s*/>)"#).unwrap_or_else(|_| unreachable!())
});
static OLD_COLOR_GROUP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<Item>\s*<indices\b.*?</Item>").unwrap_or_else(|_| unreachable!())
});
static INDICES_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(<indices\b[^>]*>)([^<]*)").unwrap_or_else(|_| unreachable!()));
static LIVERIES_CLOSE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*(/>|</liveries>)$").unwrap_or_else(|_| unreachable!()));

/// Distributes 100 probability weight across plate IDs with remainder allocated in input order (`stylePlates191`).
#[must_use]
pub fn style_plates(ids: &[u8]) -> Vec<(&'static str, u32)> {
    if ids.is_empty() {
        return Vec::new();
    }
    let n = ids.len() as u32;
    let base = 100 / n;
    let rem = (100 % n) as usize;
    ids.iter()
        .enumerate()
        .filter_map(|(i, &id)| {
            let name = *PLATE_NAMES.get(usize::from(id))?;
            Some((name, base + u32::from(i < rem)))
        })
        .collect()
}

/// Applies resolved color and plate overrides to a DLC `carvariations.meta` XML buffer (`styleXml191`).
/// Removes matched vehicle IDs from `styles`. Returns `Ok(None)` when unmodified.
pub fn patch_style_xml(
    source: &[u8],
    styles: &mut BTreeMap<String, ResolvedStyle>,
) -> Result<Option<Vec<u8>>> {
    let xml = text::latin1(source);
    let nl = if xml.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(xml.len());
    let mut cursor = 0usize;

    while let Some(head_cap) = ITEM_HEAD_RE.captures(&xml[cursor..]) {
        let head_m = head_cap.get(0).map_or(0..0, |m| m.range());
        let item_start = cursor + head_m.start;
        let body_start = cursor + head_m.end;
        let Some(end_m) = END_BOUNDARY_RE.find(&xml[body_start..]) else {
            break;
        };
        let item_end = body_start + end_m.start();

        out.push_str(&xml[cursor..item_start]);
        let head = &xml[item_start..body_start];
        let body = &xml[body_start..item_end];
        let id = head_cap[1].to_ascii_lowercase();

        if let Some(style) = styles.remove(&id) {
            let next_body = apply_xml_style(&id, body, &style, nl)?;
            out.push_str(head);
            out.push_str(&next_body);
        } else {
            out.push_str(&xml[item_start..item_end]);
        }
        cursor = item_end;
    }

    out.push_str(&xml[cursor..]);
    if out == xml {
        Ok(None)
    } else {
        Ok(Some(text::encode_latin1(&out)))
    }
}

fn apply_xml_style(id: &str, body: &str, style: &ResolvedStyle, nl: &str) -> Result<String> {
    let mut next = body.to_owned();
    if let Some(colors) = &style.colors
        && let Some(m) = COLORS_TAG_RE.find(&next)
    {
        let replacement = rewrite_colors_block(id, m.as_str(), colors, nl)?;
        next.replace_range(m.range(), &replacement);
    }
    if let Some(plates) = &style.plates
        && let Some(m) = PLATES_TAG_RE.find(&next)
    {
        let replacement = build_plates_block(plates, nl);
        next.replace_range(m.range(), &replacement);
    }
    Ok(next)
}

fn rewrite_colors_block(id: &str, original: &str, colors: &[[u8; 4]], nl: &str) -> Result<String> {
    let mut allowed = BTreeSet::new();
    for liv_m in LIVERIES_TAG_RE.find_iter(original) {
        for (i, item) in LIVERY_ITEM_RE.captures_iter(liv_m.as_str()).enumerate() {
            if &item[2] == "true" {
                allowed.insert(i);
            }
        }
    }
    let highest = allowed.iter().next_back().copied();
    let old: Vec<&str> = OLD_COLOR_GROUP_RE
        .find_iter(original)
        .map(|m| m.as_str())
        .collect();
    if old.is_empty() {
        return Err(Error::Invalid(format!("车辆外观：{id} 缺少原版颜色组")));
    }

    let mut lines = Vec::with_capacity(colors.len() + 2);
    lines.push("<colors>".to_owned());
    for (i, row) in colors.iter().enumerate() {
        let template = old.get(i).copied().unwrap_or(old[0]);
        let with_indices = INDICES_RE
            .replace(template, |caps: &Captures<'_>| {
                let open = &caps[1];
                let tail: Vec<&str> = caps[2].split_whitespace().skip(4).collect();
                let mut parts: Vec<String> = row.iter().map(u8::to_string).collect();
                parts.extend(tail.into_iter().map(str::to_owned));
                format!("{open}{}", parts.join(" "))
            })
            .into_owned();
        let group = match highest {
            Some(max_idx) => rewrite_liveries_flags(&with_indices, &allowed, max_idx, nl),
            None => with_indices,
        };
        lines.push(format!("        {group}"));
    }
    lines.push("      </colors>".to_owned());
    Ok(lines.join(nl))
}

fn rewrite_liveries_flags(
    group: &str,
    allowed: &BTreeSet<usize>,
    highest: usize,
    nl: &str,
) -> String {
    LIVERIES_TAG_RE
        .replace_all(group, |caps: &Captures<'_>| {
            let mut array = caps[0].to_owned();
            let items: Vec<(usize, String, String)> = LIVERY_ITEM_RE
                .captures_iter(&array)
                .map(|c| {
                    let end = c.get(0).map_or(0, |m| m.end());
                    (end, c[1].to_owned(), c[3].to_owned())
                })
                .collect();
            let missing = (highest + 1).saturating_sub(items.len());
            if missing > 0 {
                if let Some((end, start_tok, end_tok)) = items.last() {
                    let pad = format!("{start_tok}false{end_tok}").repeat(missing);
                    array.insert_str(*end, &pad);
                } else {
                    let extra = format!("{nl}            <Item value=\"false\" />").repeat(missing);
                    array = LIVERIES_CLOSE_RE
                        .replace(&array, |c: &Captures<'_>| {
                            let prefix = if &c[1] == "/>" { ">" } else { "" };
                            format!("{prefix}{extra}{nl}          </liveries>")
                        })
                        .into_owned();
                }
            }
            let mut index = 0usize;
            LIVERY_ITEM_RE
                .replace_all(&array, |c: &Captures<'_>| {
                    let enabled = allowed.contains(&index);
                    index += 1;
                    format!("{}{enabled}{}", &c[1], &c[3])
                })
                .into_owned()
        })
        .into_owned()
}

fn build_plates_block(plates: &[u8], nl: &str) -> String {
    let mut lines = Vec::with_capacity(plates.len() + 4);
    lines.push("<plateProbabilities>".to_owned());
    lines.push("        <Probabilities>".to_owned());
    for (name, weight) in style_plates(plates) {
        lines.push(format!(
            "          <Item><Name>{name}</Name><Value value=\"{weight}\" /></Item>"
        ));
    }
    lines.push("        </Probabilities>".to_owned());
    lines.push("      </plateProbabilities>".to_owned());
    lines.join(nl)
}
