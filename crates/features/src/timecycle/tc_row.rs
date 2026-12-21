use engine::ops::{Ctx, Error, Op, Phase, Result};
use regex::Captures;

use super::common::{edit_weather_files, file_name, row_regex, stage_missing_from_common};
use crate::support::{Map, Scalar, Targets};

pub struct TcRow;

impl Op for TcRow {
    const NAME: &'static str = "tcRow";
    const SUMMARY: &'static str = "将指定天气数值行替换成给定值";
    const EXAMPLE: &'static str =
        r#"{"w_clear.xml":{"sky_cloud_density_mult":"0 0 0 0 0 0 0 0 0 0 0 0 0"}}"#;
    const KEYS: &'static [&'static str] = &["天气文件名，* 表示全部", "天气数值行名"];
    const PHASE: Phase = Phase::TcPrepare;
    type Config = Targets<Scalar>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        stage_missing_from_common(cx, cfg.keys().cloned())?;
        let rules = cfg.clone();
        cx.defer(Phase::TcRow, move |cx| run_row(&rules, cx))
    }
}

fn run_row(cfg: &Targets<Scalar>, cx: &mut Ctx<'_, '_>) -> Result<()> {
    let row_re = row_regex()?;
    edit_weather_files(cx, |path, content| {
        let name = file_name(path);
        for (target, rows) in cfg {
            if target != "*" && !target.eq_ignore_ascii_case(name) {
                continue;
            }
            *content = apply_row_rules(content, rows, &row_re)?;
        }
        Ok(())
    })
}

fn apply_row_rules(content: &str, rows: &Map<Scalar>, row_re: &regex::Regex) -> Result<String> {
    let mut err: Option<Error> = None;
    let out = row_re.replace_all(content, |caps: &Captures<'_>| {
        if err.is_some() || caps[1] != caps[3] {
            return caps[0].to_owned();
        }
        let Some(val) = rows.get(&caps[1]) else {
            return caps[0].to_owned();
        };
        let orig_count = caps[2].split_whitespace().count();
        let raw_str = val.to_string();
        let parts: Vec<&str> = raw_str.split_whitespace().collect();
        if orig_count != 13 || parts.len() != 13 {
            err = Some(Error::Invalid(format!(
                "tcRow：{} 需要 13 个数值",
                &caps[1]
            )));
            return caps[0].to_owned();
        }
        let formatted: Vec<String> = parts
            .iter()
            .map(|p| {
                let n = p.parse::<f64>().unwrap_or(f64::NAN);
                format!("{n:.4}")
            })
            .collect();
        format!("<{}> {}</{}>", &caps[1], formatted.join(" "), &caps[1])
    });
    if let Some(error) = err {
        return Err(error);
    }
    Ok(out.into_owned())
}
