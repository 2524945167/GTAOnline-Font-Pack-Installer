//! Shared timecycle XML path discovery, 13-column row helpers, and modifier block utilities.

use std::collections::BTreeSet;

use engine::ops::{Ctx, Error, Result};
use rage::text;
use regex::{Captures, Regex};

pub(super) const TC_PREFIX: &str = "update.rpf/common/data/timecycle/";

pub(super) fn is_weather_xml(path: &str) -> bool {
    if let Some(tail) = path.strip_prefix(TC_PREFIX) {
        return tail.starts_with("w_") && tail.ends_with(".xml") && !tail.contains('/');
    }
    path.rsplit_once("/timecycle/").is_some_and(|(_, tail)| {
        tail.starts_with("w_") && tail.ends_with(".xml") && !tail.contains('/')
    })
}

pub(super) fn is_mod_xml(path: &str) -> bool {
    let Some(tail) = path.strip_prefix(TC_PREFIX) else {
        return false;
    };
    let Some(num) = tail
        .strip_prefix("timecycle_mods_")
        .and_then(|s| s.strip_suffix(".xml"))
    else {
        return false;
    };
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Lists all weather `w_*.xml` paths in `update.rpf` (both staged and original).
pub(super) fn weather_paths(cx: &Ctx<'_, '_>) -> Vec<String> {
    let mut set = BTreeSet::new();
    for p in cx.list_paths("update.rpf", TC_PREFIX) {
        if is_weather_xml(&p) {
            set.insert(p);
        }
    }
    for p in cx.staged_paths("update.rpf/") {
        if is_weather_xml(&p) {
            set.insert(p);
        }
    }
    set.into_iter().collect()
}

/// Lists all `timecycle_mods_<n>.xml` paths in `update.rpf`, staged first then untouched originals.
pub(super) fn mod_paths_ordered(cx: &Ctx<'_, '_>) -> Result<Vec<String>> {
    let mut staged = Vec::new();
    let mut rest = Vec::new();
    for p in cx.list_paths("update.rpf", TC_PREFIX) {
        if !is_mod_xml(&p) {
            continue;
        }
        if cx.is_staged(&p)? {
            staged.push(p);
        } else {
            rest.push(p);
        }
    }
    staged.extend(rest);
    Ok(staged)
}

/// Reads a vanilla timecycle file from `update.rpf` or falls back to `common.rpf` (`Ml` in Node).
pub(super) fn read_vanilla_timecycle(cx: &Ctx<'_, '_>, name: &str) -> Result<Vec<u8>> {
    let lower = name.to_ascii_lowercase();
    let upd = format!("{TC_PREFIX}{lower}");
    if let Some(bytes) = cx.original(&upd)? {
        return Ok(bytes);
    }
    let common = format!("common.rpf/data/timecycle/{lower}");
    cx.original(&common)?.ok_or_else(|| {
        Error::Invalid(format!(
            "timecycle {name}：在 update.rpf 与 common.rpf 中均找不到"
        ))
    })
}

/// Stages any explicit `w_*.xml` keys missing from `update.rpf` by copying from `common.rpf`.
pub(super) fn stage_missing_from_common(
    cx: &mut Ctx<'_, '_>,
    keys: impl IntoIterator<Item = String>,
) -> Result<()> {
    for key in keys {
        if key == "*" {
            continue;
        }
        let target = format!("{TC_PREFIX}{}", key.to_ascii_lowercase());
        if !cx.has_original(&target)? && !cx.is_staged(&target)? {
            let bytes = read_vanilla_timecycle(cx, &key)?;
            cx.stage(&target, bytes)?;
        }
    }
    Ok(())
}

/// Runs a text transform on every weather XML file, saving back only if changed.
pub(super) fn edit_weather_files(
    cx: &mut Ctx<'_, '_>,
    mut transform: impl FnMut(&str, &mut String) -> Result<()>,
) -> Result<()> {
    for path in weather_paths(cx) {
        let before = text::latin1(&cx.read(&path)?);
        let mut after = before.clone();
        transform(&path, &mut after)?;
        if after != before {
            cx.edit(&path, text::encode_latin1(&after))?;
        }
    }
    Ok(())
}

/// Matches a simple `<tag>body</tag>` XML row (without backreference; caller checks tag equality).
pub(super) fn row_regex() -> Result<Regex> {
    Regex::new(r"<([a-z0-9_]+)>([^<]*)</([a-z0-9_]+)>")
        .map_err(|err| Error::Invalid(format!("timecycle 行正则无效：{err}")))
}

pub(super) fn region_regex() -> Result<Regex> {
    Regex::new(r#"(?s)(<region name="(\w+)">)(.*?</region>)"#)
        .map_err(|err| Error::Invalid(format!("timecycle region 正则无效：{err}")))
}

pub(super) fn modifier_block_regex() -> Result<Regex> {
    Regex::new(r#"(?s)<modifier name="([^"]+)"[^>]*?(?:/>|>.*?</modifier>)"#)
        .map_err(|err| Error::Invalid(format!("timecycle modifier 正则无效：{err}")))
}

/// Copies selected 13-column cells from `donor` into `target` per region (`Ll` in Node).
pub(super) fn copy_columns_from(
    target: &str,
    donor: &str,
    cols: &[usize],
    rows_filter: Option<&[String]>,
) -> Result<String> {
    let reg_re = region_regex()?;
    let row_re = row_regex()?;
    let mut donor_map = std::collections::BTreeMap::<String, Vec<String>>::new();
    for reg in reg_re.captures_iter(donor) {
        let rname = &reg[2];
        for row in row_re.captures_iter(&reg[3]) {
            if row[1] != row[3] {
                continue;
            }
            let vals: Vec<String> = row[2].split_whitespace().map(str::to_owned).collect();
            donor_map.insert(format!("{rname}.{}", &row[1]), vals);
        }
    }
    let out = reg_re.replace_all(target, |reg: &Captures<'_>| {
        let rname = &reg[2];
        let body = row_re.replace_all(&reg[3], |row: &Captures<'_>| {
            if row[1] != row[3] {
                return row[0].to_owned();
            }
            let tag = &row[1];
            if let Some(allowed) = rows_filter
                && !allowed.iter().any(|r| r == tag)
            {
                return row[0].to_owned();
            }
            let Some(src) = donor_map.get(&format!("{rname}.{tag}")) else {
                return row[0].to_owned();
            };
            let mut cur: Vec<&str> = row[2].split_whitespace().collect();
            if src.len() != 13 || cur.len() != 13 {
                return row[0].to_owned();
            }
            for &c in cols {
                if c < 13 {
                    cur[c] = src[c].as_str();
                }
            }
            format!("<{tag}> {} </{tag}>", cur.join(" "))
        });
        format!("{}{body}", &reg[1])
    });
    Ok(out.into_owned())
}

/// Replaces matching `<modifier name="...">` blocks in `target` using blocks from `donor` (`Bl`).
pub(super) fn replace_modifiers(
    target: &str,
    donor: &str,
    names: &[String],
) -> Result<(String, usize)> {
    let re = modifier_block_regex()?;
    let want: BTreeSet<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut donor_blocks = std::collections::BTreeMap::<String, String>::new();
    for cap in re.captures_iter(donor) {
        donor_blocks.insert(cap[1].to_ascii_lowercase(), cap[0].to_owned());
    }
    let mut replaced = 0usize;
    let out = re.replace_all(target, |cap: &Captures<'_>| {
        let key = cap[1].to_ascii_lowercase();
        if !want.contains(&key) {
            return cap[0].to_owned();
        }
        if let Some(block) = donor_blocks.get(&key) {
            replaced += 1;
            block.clone()
        } else {
            cap[0].to_owned()
        }
    });
    Ok((out.into_owned(), replaced))
}

/// Replaces the first `<tag>[^<]*</tag>` occurrence without compiling a regex per field.
pub(super) fn replace_simple_tag(text: &mut String, tag: &str, value: &str) -> bool {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut from = 0usize;
    while let Some(rel) = text[from..].find(&open) {
        let start = from + rel;
        let body_start = start + open.len();
        if let Some(lt) = text[body_start..].find('<') {
            let close_start = body_start + lt;
            if text[close_start..].starts_with(&close) {
                let end = close_start + close.len();
                text.replace_range(start..end, &format!("{open}{value}{close}"));
                return true;
            }
        }
        from = body_start;
    }
    false
}

/// Matches JS `String(+(v).toFixed(4))` (rounds to 4 decimals then strips trailing zeros and `-0`).
pub(super) fn format_fixed_trim(v: f64) -> String {
    let rounded: f64 = format!("{v:.4}").parse().unwrap_or(v);
    let clean = if rounded == 0.0 { 0.0 } else { rounded };
    text::format_number(clean)
}
