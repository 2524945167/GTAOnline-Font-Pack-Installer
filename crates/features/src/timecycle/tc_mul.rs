use engine::ops::{Ctx, Error, Op, Phase, Result};
use regex::Captures;
use serde::Deserialize;

use super::common::{
    edit_weather_files, file_name, region_regex, row_regex, stage_missing_from_common,
};
use crate::support::Map;

pub struct TcMul;

#[derive(Clone, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Factor {
    #[schemars(title = "所有时段同一倍率")]
    Scalar(f64),
    #[schemars(title = "13 个时段各自的倍率")]
    Array(Vec<f64>),
}

#[derive(Clone, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum MulEntry {
    #[schemars(title = "数值行的倍率")]
    Factor(Factor),
    #[schemars(title = "只改某个区域")]
    Region(Map<Factor>),
}

impl Op for TcMul {
    const NAME: &'static str = "tcMul";
    const SUMMARY: &'static str = "对天气数值行应用倍率";
    const EXAMPLE: &'static str = r#"{"w_smog.xml":{"sky_cloud_hdr":0.8}}"#;
    const KEYS: &'static [&'static str] = &[
        "天气文件名，* 表示全部",
        "天气数值行名，或区域名",
        "区域内的数值行名",
    ];
    const PHASE: Phase = Phase::TcPrepare;
    type Config = Map<Map<MulEntry>>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        stage_missing_from_common(cx, cfg.keys().cloned())?;
        let rules = cfg.clone();
        cx.defer(Phase::TcMul, move |cx| run_mul(&rules, cx))
    }
}

fn run_mul(cfg: &Map<Map<MulEntry>>, cx: &mut Ctx<'_, '_>) -> Result<()> {
    let row_re = row_regex()?;
    let reg_re = region_regex()?;
    edit_weather_files(cx, |path, content| {
        let name = file_name(path);
        for (target, entries) in cfg {
            if target != "*" && !target.eq_ignore_ascii_case(name) {
                continue;
            }
            *content = apply_mul_entries(content, entries, &row_re, &reg_re)?;
        }
        Ok(())
    })
}

fn apply_mul_entries(
    content: &str,
    entries: &Map<MulEntry>,
    row_re: &regex::Regex,
    reg_re: &regex::Regex,
) -> Result<String> {
    let mut global = Map::<Factor>::new();
    let mut regions = Map::<&Map<Factor>>::new();
    for (k, v) in entries {
        match v {
            MulEntry::Factor(f) => {
                global.insert(k.clone(), f.clone());
            }
            MulEntry::Region(sub) => {
                regions.insert(k.clone(), sub);
            }
        }
    }
    let after_global = if global.is_empty() {
        content.to_owned()
    } else {
        scale_rows(content, &global, row_re)?
    };
    if regions.is_empty() {
        return Ok(after_global);
    }
    let mut err: Option<Error> = None;
    let out = reg_re.replace_all(&after_global, |caps: &Captures<'_>| {
        if err.is_some() {
            return caps[0].to_owned();
        }
        let Some(sub) = regions.get(&caps[2]) else {
            return caps[0].to_owned();
        };
        match scale_rows(&caps[3], sub, row_re) {
            Ok(body) => format!("{}{body}", &caps[1]),
            Err(e) => {
                err = Some(e);
                caps[0].to_owned()
            }
        }
    });
    if let Some(error) = err {
        return Err(error);
    }
    Ok(out.into_owned())
}

fn scale_rows(text: &str, factors: &Map<Factor>, row_re: &regex::Regex) -> Result<String> {
    let mut err: Option<Error> = None;
    let out = row_re.replace_all(text, |caps: &Captures<'_>| {
        if err.is_some() || caps[1] != caps[3] {
            return caps[0].to_owned();
        }
        let Some(factor) = factors.get(&caps[1]) else {
            return caps[0].to_owned();
        };
        let parts: Vec<&str> = caps[2].split_whitespace().collect();
        if parts.len() != 13 {
            err = Some(Error::Invalid(format!(
                "tcMul：{} 需要 13 个数值",
                &caps[1]
            )));
            return caps[0].to_owned();
        }
        let formatted: Vec<String> = parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let v = p.parse::<f64>().unwrap_or(f64::NAN);
                let m = match factor {
                    Factor::Scalar(s) => *s,
                    Factor::Array(arr) => arr.get(i).copied().unwrap_or(f64::NAN),
                };
                format!("{:.4}", v * m)
            })
            .collect();
        format!("<{}> {}</{}>", &caps[1], formatted.join(" "), &caps[1])
    });
    if let Some(error) = err {
        return Err(error);
    }
    Ok(out.into_owned())
}
