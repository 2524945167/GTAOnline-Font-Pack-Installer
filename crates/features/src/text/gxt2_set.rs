use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::gxt2::Gxt2;

use crate::support::Targets;

pub struct Gxt2Set;

impl Op for Gxt2Set {
    const NAME: &'static str = "gxt2Set";
    const SUMMARY: &'static str = "按文本键替换 GXT2 游戏字符串";
    const EXAMPLE: &'static str = r#"{"update.rpf/x64/patch/data/lang/chinesesimp_rel.rpf/global.gxt2":{"FM_COR_AMMO_2INT":"~1~ / ~1~"}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "文本键"];
    const PHASE: Phase = Phase::Gxt2Set;
    type Config = Targets<String>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, entries) in cfg {
            let bytes = cx.read(path)?;
            let mut table = Gxt2::parse(&bytes)
                .map_err(|err| Error::Invalid(format!("gxt2Set：{path}：{err}")))?;
            for (key, value) in entries {
                table
                    .set(key, value)
                    .map_err(|err| Error::Invalid(format!("gxt2Set：{path}：{err}")))?;
            }
            let rebuilt = table
                .to_bytes()
                .map_err(|err| Error::Invalid(format!("gxt2Set：{path}：{err}")))?;
            cx.edit(path, rebuilt)?;
        }
        Ok(())
    }
}
