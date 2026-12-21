use engine::ops::{Ctx, Op, Phase, Result};
use rage::text;

use crate::support::{Targets, edit_text};

pub struct TextAll;

impl Op for TextAll {
    const NAME: &'static str = "textAll";
    const SUMMARY: &'static str = "将目标文本中的匹配片段全部替换";
    const EXAMPLE: &'static str = r#"{"update.rpf/common/data/effects/peds/peddamage.xml":{"<ScarName>scar</ScarName>":"<ScarName>None</ScarName>"}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "要查找的原文"];
    const PHASE: Phase = Phase::TextAll;
    type Config = Targets<String>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, rules) in cfg {
            edit_text(cx, path, |content| {
                for (old, new) in rules {
                    text::literal(content, old, new)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
