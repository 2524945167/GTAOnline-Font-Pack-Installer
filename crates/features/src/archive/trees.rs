use std::path::PathBuf;

use engine::ops::{Ctx, Op, Phase, Result, tree_files};
use serde::Deserialize;

pub struct Trees;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Tree {
    /// 组件内的源目录，例如 kit:data/overlay。
    from: PathBuf,
    /// 归档内的目标目录，含归档名。
    to: String,
    #[serde(default)]
    /// 复制时跳过的相对路径。
    skip: Vec<String>,
}

impl Op for Trees {
    const NAME: &'static str = "trees";
    const SUMMARY: &'static str = "将组件目录逐层写入归档";
    const EXAMPLE: &'static str =
        r#"[{"from":"kit:data/weather","to":"update.rpf/common/data/timecycle"}]"#;
    const PHASE: Phase = Phase::Trees;
    type Config = Vec<Tree>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for tree in cfg {
            for (relative, file) in tree_files(&tree.from, &tree.skip)? {
                cx.stage_file(&format!("{}/{relative}", tree.to), &file)?;
            }
        }
        Ok(())
    }
}
