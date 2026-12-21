use std::collections::BTreeMap;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use regex::Captures;
use serde::Deserialize;

use super::common::{edit_weather_files, file_name, region_regex, row_regex};

pub struct TcTint;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct TintRule {
    /// 要调整的天气文件名，* 表示全部。
    files: Vec<String>,
    /// 颜色行的名称，去掉结尾的 _r、_g、_b，例如 light_dir_col。
    rows: Vec<String>,
    /// 要着色的列，0 到 12，依次对应一天里的 13 个时间点，第 0 列是 0 点。
    cols: Vec<usize>,
    /// 目标 RGB 颜色。
    #[schemars(extend("x-color" = "rgb"))]
    tint: [f64; 3],
    #[serde(default, rename = "minLuma")]
    /// 亮度低于这个值时提到这个值。
    min_luma: Option<f64>,
    #[serde(default, rename = "maxLuma")]
    /// 亮度高于这个值的列不改。
    max_luma: Option<f64>,
    #[serde(default)]
    /// 混色比例，0 为原色，1 为完全应用。
    mix: Option<f64>,
}

impl Op for TcTint {
    const NAME: &'static str = "tcTint";
    const SUMMARY: &'static str = "给天气里的颜色行染色，保持原来的亮度";
    const EXAMPLE: &'static str = r#"[{"files":["w_clear.xml"],"rows":["light_dir_col"],"cols":[0,11,12],"tint":[255,200,150],"mix":0.5}]"#;
    const PHASE: Phase = Phase::TcTint;
    type Config = Vec<TintRule>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cfg.is_empty() {
            return Ok(());
        }
        let reg_re = region_regex()?;
        let row_re = row_regex()?;
        edit_weather_files(cx, |path, content| {
            let name = file_name(path);
            for rule in cfg {
                if rule
                    .files
                    .iter()
                    .any(|f| f == "*" || f.eq_ignore_ascii_case(name))
                {
                    *content = apply_tint(content, rule, &reg_re, &row_re)?;
                }
            }
            Ok(())
        })
    }
}

fn luma(rgb: [f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn apply_tint(
    content: &str,
    rule: &TintRule,
    reg_re: &regex::Regex,
    row_re: &regex::Regex,
) -> Result<String> {
    let tl = luma(rule.tint);
    if tl == 0.0 {
        return Err(Error::Invalid("tcTint：目标颜色亮度不能为 0".into()));
    }
    let norm = [rule.tint[0] / tl, rule.tint[1] / tl, rule.tint[2] / tl];
    let out = reg_re.replace_all(content, |reg: &Captures<'_>| {
        let body = tint_region(&reg[3], rule, norm, row_re);
        format!("{}{body}", &reg[1])
    });
    Ok(out.into_owned())
}

fn tint_region(body: &str, rule: &TintRule, norm: [f64; 3], row_re: &regex::Regex) -> String {
    let min_l = rule.min_luma.unwrap_or(0.0);
    let max_l = rule.max_luma.unwrap_or(f64::INFINITY);
    let mix = rule.mix.unwrap_or(1.0);
    let mut parsed = BTreeMap::<String, Vec<f64>>::new();
    for row in row_re.captures_iter(body) {
        if row[1] == row[3] {
            let vals = row[2]
                .split_whitespace()
                .map(|s| s.parse::<f64>().unwrap_or(f64::NAN))
                .collect();
            parsed.insert(row[1].to_owned(), vals);
        }
    }
    let updated = compute_tinted_rows(&parsed, rule, norm, min_l, max_l, mix);
    row_re
        .replace_all(body, |row: &Captures<'_>| {
            if row[1] != row[3] {
                return row[0].to_owned();
            }
            let Some(vals) = updated.get(&row[1]) else {
                return row[0].to_owned();
            };
            let s = vals
                .iter()
                .map(|v| format!("{v:.4}"))
                .collect::<Vec<_>>()
                .join(" ");
            format!("<{}> {s}</{}>", &row[1], &row[1])
        })
        .into_owned()
}

fn compute_tinted_rows(
    parsed: &BTreeMap<String, Vec<f64>>,
    rule: &TintRule,
    norm: [f64; 3],
    min_l: f64,
    max_l: f64,
    mix: f64,
) -> BTreeMap<String, Vec<f64>> {
    let mut updated = BTreeMap::new();
    for base in &rule.rows {
        let keys = [
            format!("{base}_r"),
            format!("{base}_g"),
            format!("{base}_b"),
        ];
        let Some([r, g, b]) = keys
            .iter()
            .map(|k| parsed.get(k))
            .collect::<Option<Vec<_>>>()
            .and_then(|v| <[&Vec<f64>; 3]>::try_from(v).ok())
        else {
            continue;
        };
        if r.len() != 13 || g.len() != 13 || b.len() != 13 {
            continue;
        }
        let mut next = [r.clone(), g.clone(), b.clone()];
        for &col in &rule.cols {
            if col >= 13 {
                continue;
            }
            let s = luma([r[col], g[col], b[col]]);
            if s > max_l {
                continue;
            }
            let t = s.max(min_l);
            let orig = [r[col], g[col], b[col]];
            for c in 0..3 {
                next[c][col] = orig[c] * (1.0 - mix) + t * norm[c] * mix;
            }
        }
        for (k, v) in keys.into_iter().zip(next) {
            updated.insert(k, v);
        }
    }
    updated
}
