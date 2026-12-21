use engine::ops::{Ctx, Op, Phase, Result};
use rage::text;

use crate::support::{Scalar, Targets, xml_with_fallback};

pub struct XmlValues;

impl Op for XmlValues {
    const NAME: &'static str = "xmlValues";
    const SUMMARY: &'static str = "修改 XML 标签的 value 属性";
    const EXAMPLE: &'static str =
        r#"{"update.rpf/common/data/gameconfig.xml":{"VehicleUpperLimit":130}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "XML 标签名"];
    const PHASE: Phase = Phase::XmlValues;
    type Config = Targets<Scalar>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        xml_with_fallback(cx, cfg, Phase::DeferredValues, |content, rules| {
            for (tag, value) in rules {
                text::value(content, tag, &value.to_string(), true)?;
            }
            Ok(())
        })
    }
}
