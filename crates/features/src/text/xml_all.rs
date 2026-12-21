use engine::ops::{Ctx, Op, Phase, Result};
use rage::text;

use crate::support::{Scalar, Targets, edit_text};

pub struct XmlAll;

impl Op for XmlAll {
    const NAME: &'static str = "xmlAll";
    const SUMMARY: &'static str = "替换 XML 中所有匹配标签的值";
    const EXAMPLE: &'static str =
        r#"{"update.rpf/common/data/dispatch.meta":{"NumPedsToSpawn":0}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "XML 标签名"];
    const PHASE: Phase = Phase::XmlAll;
    type Config = Targets<Scalar>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, rules) in cfg {
            edit_text(cx, path, |content| {
                for (tag, value) in rules {
                    text::value(content, tag, &value.to_string(), false)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
