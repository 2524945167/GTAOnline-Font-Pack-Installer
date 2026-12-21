use std::collections::{BTreeMap, BTreeSet};

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::Captures;
use serde::Deserialize;

use super::common::{
    TC_PREFIX, file_name, read_vanilla_timecycle, row_regex, stage_missing_from_common,
    weather_paths,
};
use crate::support::Map;

pub struct TcCopy;

#[derive(Clone, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum CopyKeys {
    #[schemars(title = "全部（填 *）")]
    All(String),
    #[schemars(title = "只复制列出的数值行")]
    List(Vec<String>),
}

#[derive(Clone, Deserialize, schemars::JsonSchema)]
pub struct CopySpec {
    /// 提供数值的天气文件路径。
    from: String,
    /// 要复制的天气数值行名称。
    keys: CopyKeys,
}

impl Op for TcCopy {
    const NAME: &'static str = "tcCopy";
    const SUMMARY: &'static str = "从另一个天气文件复制指定数值行";
    const EXAMPLE: &'static str = r#"{"w_halloween.xml":{"from":"w_clear.xml","keys":"*"}}"#;
    const KEYS: &'static [&'static str] = &["要改的天气文件名"];
    const PHASE: Phase = Phase::TcPrepare;
    type Config = Map<CopySpec>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        stage_missing_from_common(cx, cfg.keys().cloned())?;
        let rules = cfg.clone();
        cx.defer(Phase::TcCopy, move |cx| run_copy(&rules, cx))
    }
}

fn run_copy(cfg: &Map<CopySpec>, cx: &mut Ctx<'_, '_>) -> Result<()> {
    // Snapshot all donor files before modifying any weather XML targets.
    let mut donors = BTreeMap::<String, String>::new();
    for spec in cfg.values() {
        if !donors.contains_key(&spec.from) {
            let path = format!("{TC_PREFIX}{}", spec.from.to_ascii_lowercase());
            let bytes = if cx.is_staged(&path)? {
                cx.read(&path)?
            } else {
                read_vanilla_timecycle(cx, &spec.from)?
            };
            donors.insert(spec.from.clone(), text::latin1(&bytes));
        }
    }

    let row_re = row_regex()?;
    for path in weather_paths(cx) {
        let name = file_name(&path);
        let matching: Vec<&CopySpec> = cfg
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
            .collect();
        if matching.is_empty() {
            continue;
        }
        let before = text::latin1(&cx.read(&path)?);
        let mut current = before.clone();
        for spec in matching {
            let donor = donors
                .get(&spec.from)
                .ok_or_else(|| Error::Invalid(format!("tcCopy：找不到源 {}", spec.from)))?;
            current = apply_copy_one(&current, donor, spec, &row_re)?;
        }
        if current != before {
            cx.edit(&path, text::encode_latin1(&current))?;
        }
    }
    Ok(())
}

fn apply_copy_one(
    target: &str,
    donor: &str,
    spec: &CopySpec,
    row_re: &regex::Regex,
) -> Result<String> {
    let allow: Option<BTreeSet<&str>> = match &spec.keys {
        CopyKeys::All(s) if s == "*" => None,
        CopyKeys::All(other) => {
            return Err(Error::Invalid(format!("tcCopy：无效的 keys 值 {other}")));
        }
        CopyKeys::List(list) => Some(list.iter().map(String::as_str).collect()),
    };
    let mut map = BTreeMap::<String, Vec<String>>::new();
    for cap in row_re.captures_iter(donor) {
        if cap[1] != cap[3] {
            continue;
        }
        let tag = &cap[1];
        if allow.as_ref().is_none_or(|set| set.contains(tag)) {
            map.entry(tag.to_owned())
                .or_default()
                .push(cap[0].to_owned());
        }
    }
    if let Some(set) = &allow {
        let missing: Vec<&str> = set
            .iter()
            .copied()
            .filter(|k| !map.contains_key(*k))
            .collect();
        if !missing.is_empty() {
            return Err(Error::Invalid(format!(
                "tcCopy：{} 中找不到 {}",
                spec.from,
                missing.join(", ")
            )));
        }
    }
    let mut idx = BTreeMap::<String, usize>::new();
    let out = row_re.replace_all(target, |cap: &Captures<'_>| {
        if cap[1] != cap[3] {
            return cap[0].to_owned();
        }
        let tag = &cap[1];
        let Some(list) = map.get(tag) else {
            return cap[0].to_owned();
        };
        let slot = idx.entry(tag.to_owned()).or_insert(0);
        let pos = *slot;
        *slot += 1;
        list.get(pos).cloned().unwrap_or_else(|| cap[0].to_owned())
    });
    Ok(out.into_owned())
}
