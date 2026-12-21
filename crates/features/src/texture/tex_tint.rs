use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::rsc::Ytd;
use serde::Deserialize;

use super::bc1::{decode_bc1, encode_bc1, tint_rgba};
use crate::support::{Map, Targets};

const BC1_FORMAT: u8 = 0x47;

pub struct TexTint;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct TintSpec {
    /// 原纹理中用于取样的 RGB 三通道值。
    #[schemars(extend("x-color" = "rgb"))]
    base: Vec<f64>,
    /// 目标 RGB 三通道值。
    #[schemars(extend("x-color" = "rgb"))]
    rgb: Vec<f64>,
}

impl Op for TexTint {
    const NAME: &'static str = "texTint";
    const SUMMARY: &'static str = "对 YTD 纹理重新着色";
    const EXAMPLE: &'static str = r#"{"update.rpf/x64/textures/script_txds.rpf/commonmenu.ytd":{"interaction_bgd":{"base":[45,110,185],"rgb":[142,78,198]}}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "纹理名"];
    const PHASE: Phase = Phase::TexTint;
    type Config = Targets<TintSpec>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, specs) in cfg {
            let (raw, sys, gfx) = cx.read_original_resource(path)?;
            let mut ytd = Ytd::parse_with_flags(&raw, sys, gfx)
                .map_err(|err| Error::Invalid(format!("texTint：{path}：{err}")))?;
            tint_ytd(&mut ytd, specs, path)?;
            let encoded = ytd
                .to_bytes()
                .map_err(|err| Error::Invalid(format!("texTint：{path}：{err}")))?;
            cx.edit(path, encoded)?;
        }
        Ok(())
    }
}

fn tint_ytd(ytd: &mut Ytd, specs: &Map<TintSpec>, path: &str) -> Result<()> {
    for (tex_name, spec) in specs {
        if spec.base.len() < 3 || spec.rgb.len() < 3 {
            return Err(Error::Invalid(format!(
                "texTint：{path} 的 {tex_name} 缺少 RGB 分量"
            )));
        }
        let info = ytd
            .find(tex_name)
            .ok_or_else(|| Error::Invalid(format!("texTint：{path} 找不到纹理 {tex_name}")))?
            .clone();
        if info.format != BC1_FORMAT {
            return Err(Error::Invalid(format!(
                "texTint：{tex_name} 格式为 0x{:x}，仅支持 BC1",
                info.format
            )));
        }
        let base = [spec.base[0], spec.base[1], spec.base[2]];
        let rgb = [spec.rgb[0], spec.rgb[1], spec.rgb[2]];
        for mip in &info.mips {
            let src = ytd
                .mip_bytes(&info.name, mip.level)
                .map_err(|err| Error::Invalid(format!("texTint：{err}")))?;
            let mut rgba = decode_bc1(src, usize::from(mip.width), usize::from(mip.height));
            tint_rgba(&mut rgba, base, rgb);
            let encoded = encode_bc1(&rgba, usize::from(mip.width), usize::from(mip.height));
            ytd.write_mip(&info.name, mip.level, &encoded)
                .map_err(|err| Error::Invalid(format!("texTint：{err}")))?;
        }
    }
    Ok(())
}
