use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use serde::Deserialize;

use crate::support::{Map, Scalar, Targets, xml_with_fallback};

pub struct XmlAttr;

#[derive(Clone, Deserialize, schemars::JsonSchema)]
pub struct Attributes {
    #[serde(rename = "@where")]
    /// 匹配目标 XML 标签的属性条件。
    filter: Option<Map<Vec<String>>>,
    #[serde(flatten)]
    /// 要写入的 XML 属性及其值。
    attrs: Map<Scalar>,
}

impl Op for XmlAttr {
    const NAME: &'static str = "xmlAttr";
    const SUMMARY: &'static str = "修改 XML 标签的属性";
    const EXAMPLE: &'static str = r#"{"update.rpf/common/data/levels/gta5/weather/countryside_render_ground.xml":{"colour":{"w":"0.000000"}}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "XML 标签名", "属性名"];
    const PHASE: Phase = Phase::XmlAttributes;
    type Config = Targets<Attributes>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        xml_with_fallback(cx, cfg, Phase::DeferredAttributes, |content, rules| {
            for (tag, rule) in rules {
                let filter = rule
                    .filter
                    .as_ref()
                    .map(|conditions| {
                        conditions
                            .first()
                            .map(|(key, list)| (key.as_str(), list.as_slice()))
                            .ok_or_else(|| Error::Invalid(format!("xmlAttr {tag} 的 @where 为空")))
                    })
                    .transpose()?;
                text::attributes(
                    content,
                    tag,
                    filter,
                    rule.attrs
                        .iter()
                        .map(|(key, value)| (key.as_str(), value.to_string())),
                )?;
            }
            Ok(())
        })
    }
}
