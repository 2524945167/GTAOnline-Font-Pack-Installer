use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use engine::{
    baseline::{FontBaselineCache, validate_font_baseline},
    kit::Kit,
    ops::{self, Ctx, Op, Phase, Scheduled},
};
use serde::Deserialize;
use serde_json::Value;

use super::{
    catalog::library_path,
    generate::{PlanRequest, generate},
    invalid,
    recipe::{Recipe, SizeOptions, assignments, validate_recipe},
    resolver::Donors,
};

pub(crate) struct FontCustomOp;

#[derive(Deserialize)]
pub(crate) struct Config {
    backup: PathBuf,
    kits: PathBuf,
    recipe: Recipe,
}

pub(crate) fn schedule(
    home: &Path,
    selected: &[Kit],
    params: &mut BTreeMap<String, Value>,
    trusted_update: Option<engine::baseline::FileIdentity>,
) -> Result<Option<Scheduled>, engine::compose::Error> {
    if !selected.iter().any(|kit| kit.id == "base-custom") {
        return Ok(None);
    }
    let recipe: Recipe = params
        .get("font_custom")
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    validate_recipe(&recipe).map_err(as_op)?;
    let recipe = recipe.normalized();
    params.insert("font_custom".into(), serde_json::to_value(&recipe)?);
    let backup = home.join("backup");
    static CACHE: OnceLock<FontBaselineCache> = OnceLock::new();
    let current = engine::baseline::FileIdentity::from_path(&backup.join("update.rpf"))
        .map_err(|err| as_op(err.into()))?;
    if trusted_update.is_none() || current != trusted_update {
        validate_font_baseline(&backup, Some(CACHE.get_or_init(FontBaselineCache::default)))
            .map_err(|err| as_op(err.into()))?;
    }
    Ok(Some(Scheduled::for_kit::<FontCustomOp>(
        "base-custom",
        Config {
            backup,
            kits: home.join("kits"),
            recipe,
        },
    )))
}

impl Op for FontCustomOp {
    const NAME: &'static str = "fontCustom";
    const PHASE: Phase = Phase::FontCustom;
    type Config = Config;

    fn apply(config: &Config, ctx: &mut Ctx<'_, '_>) -> ops::Result<()> {
        let (body_font_percent, en_font_percent) = ctx.font_sizes();
        let sizes = SizeOptions {
            body_font_percent,
            en_font_percent,
            bilingual_subtitles: ctx
                .config("subtitleFonts")
                .is_some_and(|value| !value.is_null()),
        };
        if !assignments(&config.recipe, sizes).is_empty() {
            for lang in fontkit::PLATFORMS {
                let path = library_path(lang);
                if ctx.is_changed(&path)? {
                    return Err(ops::Error::Invalid(format!(
                        "自定义字体与字库替换冲突：{path}"
                    )));
                }
            }
        }
        let request = PlanRequest {
            font_custom: config.recipe.clone(),
            sizes,
        };
        let mut donors = Donors::new(config.backup.clone(), config.kits.clone());
        let read = |path: &str| {
            ctx.original(path)
                .map_err(|err| invalid(err.to_string()))?
                .ok_or_else(|| invalid(format!("缺少原版字体资源：{path}")))
        };
        let current = |path: &str| ctx.read(path).map_err(|err| invalid(err.to_string()));
        let generated = generate(&mut donors, &request, &read, &current).map_err(as_op)?;
        for file in generated.files {
            ctx.edit(&file.path, file.data)?;
        }
        Ok(())
    }
}

fn as_op(error: super::Error) -> ops::Error {
    ops::Error::Invalid(error.to_string())
}
