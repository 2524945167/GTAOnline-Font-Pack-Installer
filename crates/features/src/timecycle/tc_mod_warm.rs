use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::{Captures, Regex};
use serde::Deserialize;

use super::common::{mod_paths_ordered, modifier_block_regex};

pub struct TcModWarm;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct WarmConfig {
    /// 颜色行的名称，去掉结尾的 _col_r、_col_g、_col_b，例如 light_artificial_ext_down。
    groups: Vec<String>,
    /// 匹配的色相范围，单位为度。
    hues: Vec<[f64; 2]>,
    /// 目标 RGB 颜色。
    #[schemars(extend("x-color" = "rgb"))]
    to: [f64; 3],
    #[serde(default)]
    /// 饱和度低于这个值的颜色也一起改。
    pale: Option<f64>,
    #[serde(default, rename = "minSat")]
    /// 最低饱和度。
    min_sat: Option<f64>,
}

impl Op for TcModWarm {
    const NAME: &'static str = "tcModWarm";
    const SUMMARY: &'static str = "把时间循环修饰器里指定色相的灯光改成目标颜色，保持原来的亮度";
    const EXAMPLE: &'static str = r#"{"groups":["light_artificial_ext_down","light_artificial_ext_up"],"hues":[[180,260]],"to":[255,220,180]}"#;
    const PHASE: Phase = Phase::TcModWarm;
    type Config = WarmConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let target_luma = luma(cfg.to);
        if target_luma == 0.0 {
            return Err(Error::Invalid("tcModWarm：目标暖色亮度不能为 0".into()));
        }
        let mod_re = modifier_block_regex()?;
        let group_res = compile_group_regexes(&cfg.groups)?;

        for path in mod_paths_ordered(cx)? {
            let before = text::latin1(&cx.read(&path)?);
            let after = mod_re
                .replace_all(&before, |caps: &Captures<'_>| {
                    let block = &caps[0];
                    if block.ends_with("/>") {
                        return block.to_owned();
                    }
                    warm_block(block, cfg, &group_res, target_luma)
                })
                .into_owned();
            if after != before {
                cx.edit(&path, text::encode_latin1(&after))?;
            }
        }
        Ok(())
    }
}

fn compile_group_regexes(groups: &[String]) -> Result<Vec<[Regex; 3]>> {
    let mut out = Vec::with_capacity(groups.len());
    for g in groups {
        let esc = regex::escape(g);
        let mk = |c: &str| {
            Regex::new(&format!(
                r"(<{esc}_col_{c}>)\s*([-\d.]+)(\s+[-\d.]+\s*</{esc}_col_{c}>)"
            ))
            .map_err(|err| Error::Invalid(format!("tcModWarm 正则无效：{err}")))
        };
        out.push([mk("r")?, mk("g")?, mk("b")?]);
    }
    Ok(out)
}

fn warm_block(block: &str, cfg: &WarmConfig, group_res: &[[Regex; 3]], target_luma: f64) -> String {
    let pale = cfg.pale.unwrap_or(0.0);
    let min_sat = cfg.min_sat.unwrap_or(0.0);
    let mut current = block.to_owned();
    for res in group_res {
        let mut rgb = [0.0f64; 3];
        let mut matched_all = true;
        for (i, re) in res.iter().enumerate() {
            if let Some(c) = re.captures(&current) {
                rgb[i] = c[2].parse::<f64>().unwrap_or(f64::NAN);
            } else {
                matched_all = false;
                break;
            }
        }
        if !matched_all {
            continue;
        }
        let (hue, sat) = rgb_to_hs(rgb);
        let should_warm = sat < pale
            || (cfg.hues.iter().any(|[lo, hi]| hue >= *lo && hue <= *hi) && sat >= min_sat);
        if !should_warm {
            continue;
        }
        let k = luma(rgb) / target_luma;
        for (i, re) in res.iter().enumerate() {
            let next_val = cfg.to[i] * k;
            current = re
                .replace(&current, |c: &Captures<'_>| {
                    format!("{}{next_val:.3}{}", &c[1], &c[3])
                })
                .into_owned();
        }
    }
    current
}

fn luma([r, g, b]: [f64; 3]) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn rgb_to_hs([r, g, b]: [f64; 3]) -> (f64, f64) {
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let delta = hi - lo;
    if delta == 0.0 {
        return (0.0, 0.0);
    }
    let raw = if (hi - r).abs() == 0.0 {
        ((g - b) / delta) % 6.0
    } else if (hi - g).abs() == 0.0 {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    let hue = (raw * 60.0 + 360.0) % 360.0;
    (hue, delta / hi)
}
