use std::{collections::HashSet, sync::Arc};

use engine::ops::{Ctx, Error, Result};
use rage::{
    rpf::{Archive, ChangeSet, EntryKind, EntryRef, WriteOptions},
    rsc::{DrawableLights, EmbeddedLight},
};
use regex::Regex;
use serde::Deserialize;

use super::{
    archives::{Sources, flags, format_error, resource},
    colour::{Rgb, luma, tame},
};

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Spec {
    /// 已在本次合成中挂载的归档路径。
    pack: String,
    #[serde(rename = "match")]
    /// 用于选择模型的匹配表达式。
    matcher: String,
    /// 用来取样的已有颜色。
    adopt: Option<String>,
    /// 目标 RGB 颜色。
    #[schemars(extend("x-color" = "rgb"))]
    to: Option<Rgb>,
}

pub fn apply(
    sources: &Sources,
    spec: &Spec,
    lamp: Option<Rgb>,
    cx: &mut Ctx<'_, '_>,
) -> Result<()> {
    let path = &spec.pack;
    let bytes = cx
        .mounted_archive(path)?
        .ok_or_else(|| Error::Invalid(format!("lightStyle.models：{path} 没有在本次构建中挂载")))?;
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let archive = Archive::from_bytes(Arc::from(bytes), name, Arc::clone(&sources.keys))?;
    let matcher = compile(&spec.matcher)?;
    let to = spec
        .to
        .or(lamp)
        .ok_or_else(|| Error::Invalid("lightStyle.models：缺少灯光颜色".into()))?;
    let mut changes = ChangeSet::default();
    for entry in archive
        .entries_in("")
        .filter(|entry| is_resource_model(*entry))
    {
        if matcher.is_match(entry.entry().name())
            && let Some(bytes) = style(entry, to)?
        {
            changes.put(entry.entry().path(), resource(entry, bytes)?)?;
        }
    }
    if let Some(adopt) = &spec.adopt {
        let mut existing = archive
            .entries()
            .filter(|entry| is_model(*entry))
            .map(|entry| entry.entry().name().to_ascii_lowercase())
            .collect();
        adopt_models(sources, &compile(adopt)?, to, &mut existing, &mut changes)?;
    }
    cx.edit(
        path,
        archive.rewrite_to_bytes(&changes, WriteOptions::default())?,
    )
}

fn adopt_models(
    sources: &Sources,
    matcher: &Regex,
    to: Rgb,
    existing: &mut HashSet<String>,
    changes: &mut ChangeSet,
) -> Result<()> {
    for file in &sources.x64 {
        let Ok(archive) = sources.open(file) else {
            continue;
        };
        for container in archive.archives() {
            for entry in archive
                .entries_in(container.path())
                .filter(|entry| is_resource_model(*entry))
            {
                let name = entry.entry().name().to_ascii_lowercase();
                if !existing.contains(&name)
                    && matcher.is_match(&name)
                    && let Some(bytes) = style(entry, to)?
                {
                    existing.insert(name);
                    changes.put(entry.entry().name(), resource(entry, bytes)?)?;
                }
            }
        }
    }
    Ok(())
}

fn style(entry: EntryRef<'_>, to: Rgb) -> Result<Option<Vec<u8>>> {
    let (system, _) = flags(entry)?;
    let mut model = DrawableLights::parse(&entry.read_stored()?, system)
        .map_err(|err| format_error(entry, err))?;
    let changed = model
        .edit(|light| {
            (light.colour.iter().any(|&channel| channel >= 40)
                && light.colour != to
                && tame(light.colour))
            .then(|| EmbeddedLight {
                colour: to,
                intensity: light.intensity * luma(light.colour) / luma(to),
            })
        })
        .map_err(|err| format_error(entry, err))?;
    if changed {
        Ok(Some(model.pack().map_err(|err| format_error(entry, err))?))
    } else {
        Ok(None)
    }
}

fn is_model(entry: EntryRef<'_>) -> bool {
    let name = entry.entry().name().to_ascii_lowercase();
    name.ends_with(".ydr") || name.ends_with(".yft")
}

fn is_resource_model(entry: EntryRef<'_>) -> bool {
    matches!(entry.entry().kind(), EntryKind::Resource { .. }) && is_model(entry)
}

fn compile(pattern: &str) -> Result<Regex> {
    Regex::new(&format!("(?i){pattern}"))
        .map_err(|err| Error::Invalid(format!("lightStyle.models：{err}")))
}
