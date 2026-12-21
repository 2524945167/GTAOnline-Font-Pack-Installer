//! `carStyles` kit operation (`applyCarStyles191`).

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::PathBuf,
};

use engine::{
    kit::{ColorSlot, CustomVehicleColor, VehicleStyleEntry},
    ops::{Ctx, Error, Op, Phase, Result},
};
use serde::Deserialize;

use super::{
    catalog::dlc_presence,
    colors::{ColorStock, append_traffic_colors},
    dlc_patch::{mount_dlc_patch, read_optional, save_entry},
    style_pso::{ResolvedStyle, patch_style_pso},
    style_xml::patch_style_xml,
};

const BASE_CARVARIATIONS: &str = "update.rpf/x64/data/carvariations.ymt";
const CARCOLS_GEN9: &str = "update.rpf/common/data/carcols_gen9.meta";

pub struct CarStyles;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct CarStylesConfig {
    /// 车型外观数据目录。
    data: PathBuf,
    #[serde(default)]
    /// 可用的挂载档案列表。
    mounted: Vec<String>,
    #[serde(default)]
    /// 要加入的自定义车身颜色。
    colors: Vec<CustomVehicleColor>,
    /// 要调整外观的车型列表。
    models: Vec<StyledModelSpec>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct StyledModelSpec {
    /// 车型生成 ID。
    id: String,
    #[serde(default)]
    /// 车型所属 DLC 包名。
    pack: Option<String>,
    #[serde(default)]
    /// 车型外观数据所在的归档条目。
    target: Option<String>,
    /// 该车型的配色和车牌设置。
    style: VehicleStyleEntry,
}

struct PendingTarget {
    pack: Option<String>,
    key: String,
    source: Option<Vec<u8>>,
    styles: BTreeMap<String, VehicleStyleEntry>,
}

impl Op for CarStyles {
    const NAME: &'static str = "carStyles";
    const SUMMARY: &'static str = "为指定车型设置配色和牌照";
    const EXAMPLE: &'static str =
        r#"{"data":"kit:data","models":[{"id":"adder","style":{"colors":[[0,0,0,0]]}}]}"#;
    const PHASE: Phase = Phase::CarStyles;
    type Config = CarStylesConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let present = dlc_presence(cx.game_dir());
        let dirs: HashSet<String> = cx.original_root_dirs("update.rpf").into_iter().collect();
        let mounted: HashSet<&str> = cfg.mounted.iter().map(String::as_str).collect();

        // Preserve insertion order of targets just like Node `Map`.
        let mut group_order: Vec<Option<String>> = Vec::new();
        let mut groups: BTreeMap<Option<String>, BTreeMap<String, VehicleStyleEntry>> =
            BTreeMap::new();
        for model in &cfg.models {
            if let Some(pack) = &model.pack
                && let Some(checker) = &present
                && !checker.is_present(pack)
            {
                continue;
            }
            if !groups.contains_key(&model.target) {
                group_order.push(model.target.clone());
            }
            groups
                .entry(model.target.clone())
                .or_default()
                .insert(model.id.clone(), model.style.clone());
        }

        let mut pending = Vec::with_capacity(group_order.len());
        for target in group_order {
            let styles = groups.remove(&target).unwrap_or_default();
            let (key, source) =
                load_target_source(target.as_deref(), &cfg.data, &dirs, &mounted, cx)?;
            pending.push(PendingTarget {
                pack: target,
                key,
                source,
                styles,
            });
        }

        let indices = apply_custom_colors(cfg, &pending, cx)?;
        for job in pending {
            let Some(source) = job.source else { continue };
            let mut resolved = resolve_styles(&job.styles, &indices)?;
            let next = match &job.pack {
                Some(_) => patch_style_xml(&source, &mut resolved)?,
                None => patch_style_pso(&source, &mut resolved)?,
            };
            if let Some(updated) = next {
                save_entry(cx, &job.key, updated)?;
                if let Some(pack) = &job.pack {
                    mount_dlc_patch(pack, cx)?;
                }
            }
        }
        Ok(())
    }
}

fn load_target_source(
    pack: Option<&str>,
    data_dir: &std::path::Path,
    dirs: &HashSet<String>,
    mounted: &HashSet<&str>,
    cx: &Ctx<'_, '_>,
) -> Result<(String, Option<Vec<u8>>)> {
    let key = match pack {
        Some(p) => format!("update.rpf/dlc_patch/{p}/common/data/carvariations.meta"),
        None => BASE_CARVARIATIONS.to_owned(),
    };
    if let Some(existing) = read_optional(cx, &key)? {
        return Ok((key, Some(existing)));
    }
    if let Some(p) = pack {
        let dir = format!("dlc_patch/{p}");
        if dirs.contains(&dir) || mounted.contains(p) {
            let file = data_dir
                .join("carvariations")
                .join(p)
                .join("carvariations.meta");
            if file.is_file() {
                let bytes = fs::read(&file).map_err(|source| Error::File {
                    path: file.display().to_string(),
                    source,
                })?;
                return Ok((key, Some(bytes)));
            }
        }
    }
    Ok((key, None))
}

fn apply_custom_colors(
    cfg: &CarStylesConfig,
    pending: &[PendingTarget],
    cx: &mut Ctx<'_, '_>,
) -> Result<HashMap<String, u8>> {
    let mut referenced = HashSet::new();
    for job in pending.iter().filter(|j| j.source.is_some()) {
        for style in job.styles.values() {
            if let Some(rows) = &style.colors {
                for row in rows {
                    for slot in row {
                        if let ColorSlot::Custom(id) = slot {
                            referenced.insert(id.as_str());
                        }
                    }
                }
            }
        }
    }
    let active: Vec<CustomVehicleColor> = cfg
        .colors
        .iter()
        .filter(|c| referenced.contains(c.id.as_str()))
        .cloned()
        .collect();
    let indices: HashMap<String, u8> = active
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.clone(), (223 + i) as u8))
        .collect();
    if active.is_empty() {
        return Ok(indices);
    }
    let Some(source) = read_optional(cx, CARCOLS_GEN9)? else {
        return Err(Error::Invalid(
            "自定义颜色：找不到 carcols_gen9.meta".into(),
        ));
    };
    let stock_path = cfg.data.join("color-stock.json");
    let stock_raw = fs::read_to_string(&stock_path).map_err(|source| Error::File {
        path: stock_path.display().to_string(),
        source,
    })?;
    let stock: ColorStock = serde_json::from_str(&stock_raw)
        .map_err(|e| Error::Invalid(format!("读取 color-stock.json 失败：{e}")))?;
    let next = append_traffic_colors(&source, &active, &stock)?;
    save_entry(cx, CARCOLS_GEN9, next)?;
    Ok(indices)
}

fn resolve_styles(
    styles: &BTreeMap<String, VehicleStyleEntry>,
    indices: &HashMap<String, u8>,
) -> Result<BTreeMap<String, ResolvedStyle>> {
    let mut out = BTreeMap::new();
    for (id, style) in styles {
        let colors = match &style.colors {
            Some(rows) => {
                let mut resolved_rows = Vec::with_capacity(rows.len());
                for row in rows {
                    let mut slots = [0u8; 4];
                    for (slot, dst) in row.iter().zip(&mut slots) {
                        *dst = match slot {
                            ColorSlot::Index(n) => *n,
                            ColorSlot::Custom(name) => *indices.get(name).ok_or_else(|| {
                                Error::Invalid(format!(
                                    "车辆外观：{id} 引用了不存在的自定义颜色 {name}"
                                ))
                            })?,
                        };
                    }
                    resolved_rows.push(slots);
                }
                Some(resolved_rows)
            }
            None => None,
        };
        out.insert(
            id.clone(),
            ResolvedStyle {
                colors,
                plates: style.plates.clone(),
            },
        );
    }
    Ok(out)
}
