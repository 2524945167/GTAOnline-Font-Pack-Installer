use std::path::PathBuf;

use engine::ops::{Ctx, Op, Phase, Result};
use rage::text;
use serde::Deserialize;

use super::common::{copy_columns_from, file_name, weather_paths};

pub struct TcColumns;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct ColumnsSpec {
    /// 要修改的天气文件名。
    files: Vec<String>,
    /// 组件里放同名天气文件的目录，例如 kit:data/weather。
    from: PathBuf,
    /// 要替换的列，0 到 12，依次对应一天里的 13 个时间点，第 0 列是 0 点。
    cols: Vec<usize>,
}

impl Op for TcColumns {
    const NAME: &'static str = "tcColumns";
    const SUMMARY: &'static str = "用组件里的天气文件替换指定的列（时间点）";
    const EXAMPLE: &'static str =
        r#"{"files":["w_clear.xml"],"from":"kit:data/weather","cols":[0,12]}"#;
    const PHASE: Phase = Phase::TcColumns;
    type Config = ColumnsSpec;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for path in weather_paths(cx) {
            let name = file_name(&path);
            if !cfg.files.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                continue;
            }
            let donor_bytes = cx.kit_file(&cfg.from.join(name))?;
            let donor = text::latin1(&donor_bytes);
            let before = text::latin1(&cx.read(&path)?);
            let after = copy_columns_from(&before, &donor, &cfg.cols, None)?;
            if after != before {
                cx.edit(&path, text::encode_latin1(&after))?;
            }
        }
        Ok(())
    }
}
