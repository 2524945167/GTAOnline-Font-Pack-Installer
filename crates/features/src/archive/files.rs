use std::path::PathBuf;

use engine::ops::{Ctx, Op, Phase, Result};

use crate::support::Map;

pub struct Files;

impl Op for Files {
    const NAME: &'static str = "files";
    const SUMMARY: &'static str = "将组件文件写入归档，可新增条目";
    const EXAMPLE: &'static str =
        r#"{"update.rpf/common/data/example.xml":"kit:data/example.xml"}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径"];
    const PHASE: Phase = Phase::Files;
    type Config = Map<PathBuf>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, file) in cfg {
            cx.stage_file(path, file)?;
        }
        Ok(())
    }
}
