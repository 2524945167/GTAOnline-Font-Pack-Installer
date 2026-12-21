use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;

use crate::support::Map;

/// 红、绿、蓝、不透明度，各为 0 到 255。不透明度不写就是 255。
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
#[schemars(extend("x-color" = "rgba"))]
pub struct Rgba(Vec<u8>);

pub struct HudColors;

impl Op for HudColors {
    const NAME: &'static str = "hudColors";
    const SUMMARY: &'static str = "按名称修改 HUD 调色板";
    const EXAMPLE: &'static str = r#"{"HUD_COLOUR_WHITE":[255,255,255,255]}"#;
    const KEYS: &'static [&'static str] = &["HUD 颜色名"];
    const PHASE: Phase = Phase::HudColors;
    type Config = Map<Rgba>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let path = "update.rpf/common/data/ui/hudcolor.dat";
        let original = cx
            .original(path)?
            .ok_or_else(|| Error::Missing(path.into()))?;
        let mut content = text::latin1(&original);
        for (name, color) in cfg {
            let mut rgba = color.0.clone();
            rgba.resize(4, 255);
            text::hud_color(&mut content, name, &rgba)?;
        }
        cx.edit(path, text::encode_latin1(&content))
    }
}
