use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::rsc::Ytd;

use crate::support::Map;

pub struct TexClear;

impl Op for TexClear {
    const NAME: &'static str = "texClear";
    const SUMMARY: &'static str = "将指定的 YTD 纹理清空";
    const EXAMPLE: &'static str =
        r#"{"update.rpf/x64/data/cdimages/scaleform_generic.rpf/turret_cam.ytd":["green_bg"]}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径"];
    const PHASE: Phase = Phase::TexClear;
    type Config = Map<Vec<String>>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, names) in cfg {
            let (raw, sys, gfx) = cx.read_original_resource(path)?;
            let mut ytd = Ytd::parse_with_flags(&raw, sys, gfx)
                .map_err(|err| Error::Invalid(format!("texClear：{path}：{err}")))?;
            for name in names {
                let info = ytd
                    .find(name)
                    .ok_or_else(|| Error::Invalid(format!("texClear：{path} 找不到纹理 {name}")))?
                    .clone();
                for mip in &info.mips {
                    let bytes = ytd
                        .mip_bytes_mut(&info.name, mip.level)
                        .map_err(|err| Error::Invalid(format!("texClear：{err}")))?;
                    bytes.fill(0);
                }
            }
            let encoded = ytd
                .to_bytes()
                .map_err(|err| Error::Invalid(format!("texClear：{path}：{err}")))?;
            cx.edit(path, encoded)?;
        }
        Ok(())
    }
}
