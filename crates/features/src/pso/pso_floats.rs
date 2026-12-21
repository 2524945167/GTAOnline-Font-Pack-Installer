use engine::ops::{Ctx, Op, Phase, Result};

use super::{PsoConfig, apply_pso_floats};

pub struct PsoFloats;

impl Op for PsoFloats {
    const NAME: &'static str = "psoFloats";
    const SUMMARY: &'static str = "设置 PSO 元数据结构中的浮点值";
    const EXAMPLE: &'static str =
        r#"{"update.rpf/x64/data/metadata/explosion.ymt":{"CExplosionTagData":{"camShake":0.5}}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "结构名", "字段名"];
    const PHASE: Phase = Phase::PsoFloats;
    type Config = PsoConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        apply_pso_floats(cfg, cx, false)
    }
}
