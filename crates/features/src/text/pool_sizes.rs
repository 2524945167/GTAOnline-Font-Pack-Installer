use engine::ops::{Ctx, Op, Phase, Result};
use rage::text;

use crate::support::{Map, edit_text};

pub struct PoolSizes;

impl Op for PoolSizes {
    const NAME: &'static str = "poolSizes";
    const SUMMARY: &'static str = "设置游戏配置中的资源池容量";
    const EXAMPLE: &'static str = r#"{"Vehicles":300}"#;
    const KEYS: &'static [&'static str] = &["资源池名"];
    const PHASE: Phase = Phase::PoolSizes;
    type Config = Map<u64>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        edit_text(cx, "update.rpf/common/data/gameconfig.xml", |content| {
            for (pool, size) in cfg {
                text::pool_size(content, pool, *size)?;
            }
            Ok(())
        })
    }
}
