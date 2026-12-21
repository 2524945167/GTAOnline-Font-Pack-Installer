use engine::ops::{Ctx, Op, Phase, Result};
use rage::text;

use crate::support::{Targets, edit_text};

pub struct XmlScale;

impl Op for XmlScale {
    const NAME: &'static str = "xmlScale";
    const SUMMARY: &'static str = "将 XML 中指定字段的数值乘以系数";
    const EXAMPLE: &'static str =
        r#"{"update.rpf/common/data/dispatch.meta":{"NumPedsToSpawn":0.5}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "XML 标签名"];
    const PHASE: Phase = Phase::XmlScale;
    type Config = Targets<f64>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, rules) in cfg {
            edit_text(cx, path, |content| {
                for (tag, factor) in rules {
                    text::scale_value(content, tag, *factor)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
