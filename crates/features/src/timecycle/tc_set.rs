use engine::ops::{Ctx, Op, Phase, Result};
use regex::Captures;

use super::common::{edit_weather_files, row_regex};
use crate::support::{Map, Scalar};

pub struct TcSet;

impl Op for TcSet {
    const NAME: &'static str = "tcSet";
    const SUMMARY: &'static str = "将指定天气数值行的各列设为同一值";
    const EXAMPLE: &'static str = r#"{"postfx_noise":0}"#;
    const KEYS: &'static [&'static str] = &["天气数值行名"];
    const PHASE: Phase = Phase::TcSet;
    type Config = Map<Scalar>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let row_re = row_regex()?;
        edit_weather_files(cx, |_, content| {
            let edited = row_re.replace_all(content, |caps: &Captures<'_>| {
                if caps[1] != caps[3] {
                    return caps[0].to_owned();
                }
                let Some(val) = cfg.get(&caps[1]) else {
                    return caps[0].to_owned();
                };
                if caps[2].split_whitespace().count() != 13 {
                    return caps[0].to_owned();
                }
                let text = val.to_string();
                let repeated = std::iter::repeat_n(text.as_str(), 13)
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("<{}> {repeated} </{}>", &caps[1], &caps[1])
            });
            *content = edited.into_owned();
            Ok(())
        })
    }
}
