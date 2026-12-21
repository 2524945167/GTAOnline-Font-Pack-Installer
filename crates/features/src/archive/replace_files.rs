use std::path::PathBuf;

use engine::ops::{Ctx, Op, Phase, Result};

use crate::support::Map;

pub struct ReplaceFiles;

impl Op for ReplaceFiles {
    const NAME: &'static str = "replaceFiles";
    const SUMMARY: &'static str = "用组件文件替换归档内已有条目";
    const EXAMPLE: &'static str =
        r#"{"common.rpf/data/levels/gta5/water.xml":"kit:data/water.xml"}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径"];
    const PHASE: Phase = Phase::ReplaceFiles;
    type Config = Map<PathBuf>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, file) in cfg {
            cx.replace_file(path, file)?;
        }
        Ok(())
    }
}
