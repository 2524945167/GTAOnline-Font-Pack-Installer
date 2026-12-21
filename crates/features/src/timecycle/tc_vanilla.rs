use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use serde::Deserialize;

use super::common::{TC_PREFIX, copy_columns_from, file_name, weather_paths};

pub struct TcVanilla;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct VanillaRule {
    /// 要恢复的天气文件名，* 表示全部。
    files: Vec<String>,
    /// 要恢复的数值行名称。
    rows: Vec<String>,
    #[serde(default)]
    /// 要恢复的列，0 到 12；不写表示全部。
    cols: Option<Vec<usize>>,
    #[serde(default)]
    /// 改从另一个原版天气文件取值，不写就用同名文件。
    donor: Option<String>,
}

const ALL_COLS: [usize; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl Op for TcVanilla {
    const NAME: &'static str = "tcVanilla";
    const SUMMARY: &'static str = "将指定天气数值行恢复为原版";
    const EXAMPLE: &'static str =
        r#"[{"files":["w_clear.xml"],"rows":["light_dir_mult"],"donor":"w_xmas.xml"}]"#;
    const PHASE: Phase = Phase::TcVanilla;
    type Config = Vec<VanillaRule>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for path in weather_paths(cx) {
            let name = file_name(&path);
            let has_orig = cx.has_original(&path)?;
            let before = text::latin1(&cx.read(&path)?);
            let mut current = before.clone();

            for rule in cfg {
                let matched = rule.files.iter().any(|f| {
                    if f == "*" {
                        rule.donor.is_none() && has_orig
                    } else {
                        f.eq_ignore_ascii_case(name)
                    }
                });
                if !matched {
                    continue;
                }
                let donor_path = match &rule.donor {
                    Some(d) => format!("{TC_PREFIX}{}", d.to_ascii_lowercase()),
                    None => path.clone(),
                };
                let donor_bytes = cx.original(&donor_path)?.ok_or_else(|| {
                    Error::Invalid(format!(
                        "tcVanilla：原版归档中找不到 {}",
                        rule.donor.as_deref().unwrap_or(name)
                    ))
                })?;
                let donor = text::latin1(&donor_bytes);
                let cols = rule.cols.as_deref().unwrap_or(&ALL_COLS);
                current = copy_columns_from(&current, &donor, cols, Some(&rule.rows))?;
            }

            if current != before {
                cx.edit(&path, text::encode_latin1(&current))?;
            }
        }
        Ok(())
    }
}
