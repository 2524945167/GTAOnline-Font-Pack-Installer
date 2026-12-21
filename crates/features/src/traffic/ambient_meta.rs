//! Minimal ambient-traffic eligibility fixes for `vehicles.meta` (`fixAmbientMeta191`).

use std::collections::HashSet;

const MODEL_OPEN: &str = "<modelName>";
const MODEL_CLOSE: &str = "</modelName>";
const INIT_CLOSE: &str = "</InitDatas>";

/// Edits selected cars and custom police cars in a Latin-1 `vehicles.meta` so ambient road traffic
/// does not block them; `few` only raises the limits of the cars. Returns `Some(updated)` if any vehicle item changed, or `None` otherwise.
pub fn fix_ambient_meta(
    text: &str,
    car_ids: &HashSet<String>,
    cop_ids: &HashSet<String>,
    few: bool,
    seen: &mut HashSet<String>,
) -> Option<String> {
    let mut changed = false;
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;

    while let Some(rel_start) = text[cursor..].find(MODEL_OPEN) {
        let start = cursor + rel_start;
        let name_start = start + MODEL_OPEN.len();
        let Some(rel_close) = text[name_start..].find(MODEL_CLOSE) else {
            break;
        };
        let name_end = name_start + rel_close;
        let raw_id = &text[name_start..name_end];
        if raw_id.contains('<') {
            out.push_str(&text[cursor..name_start]);
            cursor = name_start;
            continue;
        }
        let after_name = name_end + MODEL_CLOSE.len();
        let next_model = text[after_name..].find(MODEL_OPEN);
        let next_init = text[after_name..].find(INIT_CLOSE);
        let Some(end_rel) = min_option(next_model, next_init) else {
            break;
        };
        let end = after_name + end_rel;

        out.push_str(&text[cursor..start]);
        let item = &text[start..end];
        let id = raw_id.trim().to_ascii_lowercase();
        let is_car = car_ids.contains(&id);
        if is_car || cop_ids.contains(&id) {
            seen.insert(id);
            let edited = edit_vehicle_item(item, few && is_car);
            if edited != item {
                changed = true;
            }
            out.push_str(&edited);
        } else {
            out.push_str(item);
        }
        cursor = end;
    }

    if !changed {
        return None;
    }
    out.push_str(&text[cursor..]);
    Some(out)
}

fn edit_vehicle_item(item: &str, few: bool) -> String {
    let mut out = item.replacen(
        "<swankness>SWANKNESS_5</swankness>",
        "<swankness>SWANKNESS_4</swankness>",
        1,
    );
    out = fix_flags(&out);
    out = fix_num_tag(
        &out,
        "maxNum",
        |n| n < if few { 999.0 } else { 5.0 },
        if few { "999" } else { "10" },
    );
    out = fix_num_tag(
        &out,
        "identicalModelSpawnDistance",
        |n| n > if few { 0.0 } else { 40.0 },
        if few { "0" } else { "20" },
    );
    out = fix_num_tag(
        &out,
        "maxNumOfSameColor",
        |n| n < if few { 999.0 } else { 5.0 },
        if few { "999" } else { "10" },
    );
    fix_num_tag(
        &out,
        "frequency",
        |n| n < if few { 100.0 } else { 40.0 },
        if few { "100" } else { "50" },
    )
}

fn fix_flags(item: &str) -> String {
    let Some(open) = item.find("<flags>") else {
        return item.to_owned();
    };
    let body_start = open + "<flags>".len();
    let Some(rel_close) = item[body_start..].find("</flags>") else {
        return item.to_owned();
    };
    let body = &item[body_start..body_start + rel_close];
    if body.contains('<') {
        return item.to_owned();
    }
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let kept: Vec<&str> = tokens
        .iter()
        .copied()
        .filter(|&f| f != "FLAG_DONT_SPAWN_AS_AMBIENT" && f != "FLAG_SMALL_WORKER")
        .collect();
    if kept.len() == tokens.len() {
        return item.to_owned();
    }
    let close_end = body_start + rel_close + "</flags>".len();
    let mut out = String::with_capacity(item.len());
    out.push_str(&item[..open]);
    out.push_str("<flags>");
    out.push_str(&kept.join(" "));
    out.push_str("</flags>");
    out.push_str(&item[close_end..]);
    out
}

fn fix_num_tag<F>(item: &str, tag: &str, should_replace: F, value: &str) -> String
where
    F: FnOnce(f64) -> bool,
{
    let needle = format!("<{tag} value=\"");
    let Some(start) = item.find(&needle) else {
        return item.to_owned();
    };
    let val_start = start + needle.len();
    let Some(rel_quote) = item[val_start..].find('"') else {
        return item.to_owned();
    };
    let cur_str = &item[val_start..val_start + rel_quote];
    let cur = parse_js_number(cur_str);
    if !cur.is_nan() && should_replace(cur) {
        let val_end = val_start + rel_quote;
        let mut out = String::with_capacity(item.len());
        out.push_str(&item[..val_start]);
        out.push_str(value);
        out.push_str(&item[val_end..]);
        out
    } else {
        item.to_owned()
    }
}

fn parse_js_number(s: &str) -> f64 {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

fn min_option(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}
