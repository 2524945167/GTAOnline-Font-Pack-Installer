use engine::ops::{Ctx, Op, Phase, Result};

use super::{PsoConfig, apply_pso_floats};

pub struct PsoMul;

impl Op for PsoMul {
    const NAME: &'static str = "psoMul";
    const SUMMARY: &'static str = "按倍率缩放 PSO 元数据的浮点值";
    const EXAMPLE: &'static str =
        r#"{"update.rpf/x64/data/metadata/explosion.ymt":{"CExplosionTagData":{"camShake":0.5}}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "结构名", "字段名"];
    const PHASE: Phase = Phase::PsoMul;
    type Config = PsoConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        apply_pso_floats(cfg, cx, true)
    }
}
