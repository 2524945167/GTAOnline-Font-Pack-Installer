use engine::ops::{Ctx, Op, Phase, Result};
use regex::Captures;
use serde::Deserialize;

use super::common::{edit_weather_files, format_fixed_trim, row_regex};
use crate::support::Map;

pub struct TcNight;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct NightRule {
    /// 要调整的时间列索引，从 0 开始。
    cols: Vec<usize>,
    #[serde(default)]
    /// 按参数名指定固定值。
    set: Map<f64>,
    #[serde(default)]
    /// 按参数名指定最小值。
    min: Map<f64>,
    #[serde(default)]
    /// 按参数名指定倍率。
    scale: Map<f64>,
    #[serde(default)]
    /// 按参数名指定增加量。
    add: Map<f64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum NightConfig {
    #[schemars(title = "一条规则")]
    One(Box<NightRule>),
    #[schemars(title = "多条规则")]
    Many(Vec<NightRule>),
}

impl Op for TcNight {
    const NAME: &'static str = "tcNight";
    const SUMMARY: &'static str = "按时间列调整夜间光照";
    const EXAMPLE: &'static str = r#"{"cols":[0,1,2],"min":{"postfx_vignetting_intensity":0.15}}"#;
    const KEYS: &'static [&'static str] = &["天气数值行名"];
    const PHASE: Phase = Phase::TcNight;
    type Config = NightConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let rules: &[NightRule] = match cfg {
            NightConfig::One(one) => std::slice::from_ref(one.as_ref()),
            NightConfig::Many(many) => many.as_slice(),
        };
        let row_re = row_regex()?;
        edit_weather_files(cx, |_, content| {
            for rule in rules {
                *content = apply_night_rule(content, rule, &row_re);
            }
            Ok(())
        })
    }
}

fn apply_night_rule(content: &str, rule: &NightRule, row_re: &regex::Regex) -> String {
    row_re
        .replace_all(content, |caps: &Captures<'_>| {
            if caps[1] != caps[3] {
                return caps[0].to_owned();
            }
            let tag = &caps[1];
            let op = if let Some(&v) = rule.set.get(tag) {
                Some(NightOp::Set(v))
            } else if let Some(&v) = rule.min.get(tag) {
                Some(NightOp::Min(v))
            } else if let Some(&v) = rule.scale.get(tag) {
                Some(NightOp::Scale(v))
            } else {
                rule.add.get(tag).copied().map(NightOp::Add)
            };
            let Some(op) = op else {
                return caps[0].to_owned();
            };
            let mut tokens: Vec<String> = caps[2].split_whitespace().map(str::to_owned).collect();
            if tokens.len() != 13 || tokens.iter().any(|t| t.parse::<f64>().is_err()) {
                return caps[0].to_owned();
            }
            for &col in &rule.cols {
                if col >= 13 {
                    continue;
                }
                let cur = tokens[col].parse::<f64>().unwrap_or(0.0);
                let next = match op {
                    NightOp::Set(v) => v,
                    NightOp::Min(v) => cur.max(v),
                    NightOp::Scale(v) => cur * v,
                    NightOp::Add(v) => cur + v,
                };
                tokens[col] = format_fixed_trim(next);
            }
            format!("<{tag}> {} </{tag}>", tokens.join(" "))
        })
        .into_owned()
}

#[derive(Clone, Copy)]
enum NightOp {
    Set(f64),
    Min(f64),
    Scale(f64),
    Add(f64),
}
