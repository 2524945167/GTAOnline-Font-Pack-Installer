mod archives;
mod colour;
mod lod;
mod map;
mod models;

use std::path::PathBuf;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use serde::Deserialize;

use self::{
    archives::Sources,
    colour::{Cool, Probe, Rgb},
    map::{LampPositions, ReferenceLights},
};

pub struct LightStyle;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
enum OneOrMany<T> {
    #[schemars(title = "一个")]
    One(T),
    #[schemars(title = "多个")]
    Many(Vec<T>),
}

impl<T> OneOrMany<T> {
    fn values(&self) -> &[T] {
        match self {
            Self::One(value) => std::slice::from_ref(value),
            Self::Many(values) => values,
        }
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// 灯光样式源文件，可提供一个或多个路径。
    from: Option<OneOrMany<PathBuf>>,
    /// 游戏灯光样式配置文件。
    game: Option<PathBuf>,
    /// 远景灯光源归档文件。
    lod: Option<PathBuf>,
    /// 远景灯光在源归档中的内部路径。
    lod_inner: Option<String>,
    #[serde(default)]
    /// 要写入的远景灯归档路径。
    lod_targets: Vec<String>,
    /// 要对已挂载归档中的模型执行的灯光改色规则。
    models: Option<OneOrMany<models::Spec>>,
    /// 冷色调调整规则。
    cool: Option<Cool>,
    /// 灯具目标 RGB 颜色。
    #[schemars(extend("x-color" = "rgb"))]
    lamp: Option<Rgb>,
    #[serde(default)]
    /// 为真时也处理额外灯具。
    lamp_extra: bool,
    /// 按世界坐标范围设置灯光。
    probe: Option<Probe>,
}

impl Op for LightStyle {
    const NAME: &'static str = "lightStyle";
    const SUMMARY: &'static str = "应用灯光样式及其天气配置";
    const EXAMPLE: &'static str = r#"{"lamp":[255,235,205]}"#;
    const PHASE: Phase = Phase::LightStyle;
    type Config = Config;

    fn apply(cfg: &Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let game = cfg
            .game
            .as_deref()
            .or_else(|| cx.game_dir())
            .ok_or_else(|| Error::Invalid("lightStyle：找不到游戏目录".into()))?;
        let sources = Sources::new(game, cx.keys()?)?;
        let references =
            ReferenceLights::load(cfg.from.as_ref().map_or(&[], OneOrMany::values), &sources)?;
        let mut positions = LampPositions::default();
        if cfg.from.is_some() || cfg.lamp.is_some() || cfg.probe.is_some() {
            positions = map::apply(&sources, cfg, references, cx)?;
        }
        if let Some(path) = &cfg.lod {
            lod::apply(&sources, cfg, path, positions, cx)?;
        }
        for spec in cfg.models.as_ref().map_or(&[][..], OneOrMany::values) {
            models::apply(&sources, spec, cfg.lamp, cx)?;
        }
        Ok(())
    }
}

fn fixed(position: [f64; 3], digits: u32) -> [String; 3] {
    let scale = 10_u32.pow(digits);
    position.map(|value| {
        if !value.is_finite() || value.abs() >= 1e21 {
            return value.to_string();
        }
        // Coordinates came from f32; multiplying by 10 or 100 is exact here.
        let units = (value.abs() * f64::from(scale)).round() as u128;
        let scale = u128::from(scale);
        let sign = if value < 0.0 { "-" } else { "" };
        let (whole, fraction) = (units / scale, units % scale);
        format!("{sign}{whole}.{fraction:0width$}", width = digits as usize)
    })
}

fn vote<K: Eq + std::hash::Hash, V>(counts: &indexmap::IndexMap<K, (usize, V)>) -> Option<&V> {
    counts
        .values()
        .rev()
        .max_by_key(|(count, _)| count)
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::{fixed, vote};

    #[test]
    fn position_keys_round_midpoints_like_node() {
        assert_eq!(
            fixed([0.125, -0.125, -0.001], 2),
            ["0.13", "-0.13", "-0.00"]
        );
        assert_eq!(fixed([-0.0, -0.25, 0.25], 1), ["0.0", "-0.3", "0.3"]);
    }

    #[test]
    fn votes_keep_the_first_candidate_on_a_tie() {
        let votes = indexmap::IndexMap::from([(1, (2, "first")), (2, (2, "second"))]);
        assert_eq!(vote(&votes), Some(&"first"));
    }
}
