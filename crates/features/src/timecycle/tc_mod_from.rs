use std::path::PathBuf;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use serde::Deserialize;

use super::common::{mod_paths_ordered, replace_modifiers};

pub struct TcModFrom;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct ModFromSpec {
    /// 包含修饰器的源文件路径。
    from: PathBuf,
    /// 要复制的修饰器名称。
    names: Vec<String>,
}

impl Op for TcModFrom {
    const NAME: &'static str = "tcModFrom";
    const SUMMARY: &'static str = "从指定文件复制时间循环修饰器";
    const EXAMPLE: &'static str = r#"[{"from":"kit:data/modifiers.xml","names":["underwater"]}]"#;
    const PHASE: Phase = Phase::TcModFrom;
    type Config = Vec<ModFromSpec>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let mod_files = mod_paths_ordered(cx)?;
        for spec in cfg {
            let donor = text::latin1(&cx.kit_file(&spec.from)?);
            let mut found = 0usize;
            for path in &mod_files {
                let staged = cx.is_staged(path)?;
                if !staged && found >= spec.names.len() {
                    break;
                }
                let before = text::latin1(&cx.read(path)?);
                let (after, count) = replace_modifiers(&before, &donor, &spec.names)?;
                if count > 0 || (staged && after != before) {
                    cx.edit(path, text::encode_latin1(&after))?;
                }
                found += count;
            }
            if found < spec.names.len() {
                return Err(Error::Invalid(format!(
                    "tcModFrom：在 timecycle_mods 中仅找到 {found}/{} 个 modifier：[{}]",
                    spec.names.len(),
                    spec.names.join(", ")
                )));
            }
        }
        Ok(())
    }
}
