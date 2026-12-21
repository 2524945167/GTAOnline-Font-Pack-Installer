use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;

use super::common::{TC_PREFIX, is_mod_xml, replace_modifiers};

pub struct TcModVanilla;

impl Op for TcModVanilla {
    const NAME: &'static str = "tcModVanilla";
    const SUMMARY: &'static str = "把指定的时间循环修饰器恢复成原版，用来撤销其他组件的改动";
    const EXAMPLE: &'static str = r#"["underwater"]"#;
    const PHASE: Phase = Phase::TcModVanilla;
    type Config = Vec<String>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cfg.is_empty() {
            return Ok(());
        }
        // Files no component touched are already vanilla.
        let mut touched = false;
        let mut total = 0usize;
        for path in cx.staged_paths(TC_PREFIX) {
            if !is_mod_xml(&path) {
                continue;
            }
            let Some(orig_bytes) = cx.original(&path)? else {
                continue;
            };
            touched = true;
            let before = text::latin1(&cx.read(&path)?);
            let donor = text::latin1(&orig_bytes);
            let (after, count) = replace_modifiers(&before, &donor, cfg)?;
            if after != before {
                cx.edit(&path, text::encode_latin1(&after))?;
            }
            total += count;
        }
        if touched && total == 0 {
            return Err(Error::Invalid(format!(
                "tcModVanilla：原版 timecycle_mods 中找不到 [{}]",
                cfg.join(", ")
            )));
        }
        Ok(())
    }
}
