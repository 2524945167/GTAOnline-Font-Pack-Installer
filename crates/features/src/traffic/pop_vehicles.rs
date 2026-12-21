//! `popVehicles` kit operation (`popVehicles191` and M 2227-2250 orchestration).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use serde::Deserialize;

use super::{
    ambient_meta::fix_ambient_meta,
    catalog::{dlc_presence, joaat_lower},
    cops_dispatch::patch_cops_dispatch,
    dlc_patch::{mount_dlc_patch, read_optional, save_entry},
    group_plan::{FEW_THRESHOLD, GroupSets, is_vehicles_meta_path, pick_slice},
    pop_groups::rewrite_pop_groups,
};

const DISPATCH_META: &str = "update.rpf/common/data/dispatch.meta";

pub struct PopVehicles;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct PopVehiclesConfig {
    /// 目标 popgroups.ymt 游戏路径。
    file: String,
    #[serde(default)]
    /// 车型数据目录。
    data: Option<PathBuf>,
    /// 可用于车流的车型列表。
    models: Vec<ModelSpec>,
    #[serde(default = "default_true", rename = "customCars")]
    /// 是否使用配置提供的车型。
    custom_cars: bool,
    #[serde(default)]
    /// 自定义警车派遣规则。
    dispatch: Option<DispatchSpec>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ModelSpec {
    /// 车型生成 ID。
    id: String,
    #[serde(default)]
    /// 车型所属 DLC 包名。
    pack: Option<String>,
    #[serde(default)]
    /// 标记为摩托车等二轮车型。
    cycle: bool,
}

/// Custom police cars: they replace the patrol groups and the police car dispatch responses.
#[derive(Deserialize, schemars::JsonSchema)]
struct DispatchSpec {
    /// 用于派遣的警车车型 ID。
    cops: Vec<String>,
    #[serde(rename = "policeSets")]
    /// 需要更新的派遣集合名称。
    police_sets: Vec<String>,
}

const VANILLA_COPS: [&str; 3] = ["police", "police2", "police3"];
const PATROL_GROUPS: [u32; 2] = [0x06c9_9183, 0xd819_e32c];

#[derive(Default, Deserialize, schemars::JsonSchema)]
struct VehicleSources {
    #[serde(default)]
    routes: HashMap<String, String>,
    #[serde(default)]
    big: Vec<String>,
}

struct ModelPools {
    all: Vec<u32>,
    cycles: Vec<u32>,
    big: Vec<u32>,
    normal: Vec<u32>,
    split_big: bool,
}

fn default_true() -> bool {
    true
}

impl Op for PopVehicles {
    const NAME: &'static str = "popVehicles";
    const SUMMARY: &'static str = "配置车流车辆池及警车派遣";
    const EXAMPLE: &'static str =
        r#"{"file":"update.rpf/x64/levels/gta5/popgroups.ymt","models":[{"id":"adder"}]}"#;
    const PHASE: Phase = Phase::PopVehicles;
    type Config = PopVehiclesConfig;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if !cx.has_original(&cfg.file)? {
            return Err(Error::Invalid(format!(
                "popVehicles: {} not in vanilla",
                cfg.file
            )));
        }
        let present = dlc_presence(cx.game_dir());
        let models: Vec<&ModelSpec> = cfg
            .models
            .iter()
            .filter(|m| {
                m.pack
                    .as_deref()
                    .is_none_or(|pack| present.as_ref().is_none_or(|p| p.is_present(pack)))
            })
            .collect();
        if models.is_empty() {
            return Err(Error::Invalid(
                "自定义车型：至少要选 1 辆游戏里有的车".into(),
            ));
        }

        let sources = load_vehicle_sources(cfg.data.as_deref())?;
        let few = models.len() < FEW_THRESHOLD;
        let car_ids: HashSet<String> = if cfg.custom_cars {
            models.iter().map(|m| m.id.clone()).collect()
        } else {
            HashSet::new()
        };
        update_popgroups(cfg, &models, &sources, few, cx)?;
        update_vehicles_metas(cfg, &car_ids, &sources, few, cx)?;
        update_dispatch(cfg.dispatch.as_ref(), cx)
    }
}

fn build_model_pools(models: &[&ModelSpec], sources: &VehicleSources) -> ModelPools {
    let big_set: HashSet<&str> = sources.big.iter().map(String::as_str).collect();
    let all = models.iter().map(|m| joaat_lower(&m.id)).collect();
    let cycles = models
        .iter()
        .filter(|m| m.cycle)
        .map(|m| joaat_lower(&m.id))
        .collect();
    let big: Vec<u32> = models
        .iter()
        .filter(|m| big_set.contains(m.id.as_str()))
        .map(|m| joaat_lower(&m.id))
        .collect();
    let normal: Vec<u32> = models
        .iter()
        .filter(|m| !big_set.contains(m.id.as_str()))
        .map(|m| joaat_lower(&m.id))
        .collect();
    let split_big = !big.is_empty() && !normal.is_empty();
    ModelPools {
        all,
        cycles,
        big,
        normal,
        split_big,
    }
}

fn update_popgroups(
    cfg: &PopVehiclesConfig,
    models: &[&ModelSpec],
    sources: &VehicleSources,
    few: bool,
    cx: &mut Ctx<'_, '_>,
) -> Result<()> {
    let pop_raw = cx.read(&cfg.file)?;
    let pools = build_model_pools(models, sources);
    let groups = GroupSets::build(few);
    let patrol: Option<Vec<u32>> = cfg
        .dispatch
        .as_ref()
        .map(|d| d.cops.iter().map(|s| joaat_lower(s)).collect());

    let mut filled = 0usize;
    let mut big_filled = 0usize;
    let next = rewrite_pop_groups(&pop_raw, |name| {
        if let Some(cops) = &patrol
            && PATROL_GROUPS.contains(&name)
        {
            return Some(cops.clone());
        }
        if !cfg.custom_cars {
            return None;
        }
        if groups.road.contains(&name) {
            if pools.split_big && groups.big.contains(&name) {
                let slice = pick_slice(&pools.big, big_filled);
                big_filled += 1;
                return Some(slice);
            }
            let pool = if pools.split_big {
                &pools.normal
            } else {
                &pools.all
            };
            let slice = pick_slice(pool, filled);
            filled += 1;
            return Some(slice);
        }
        (!pools.cycles.is_empty() && groups.cycle.contains(&name)).then(|| pools.cycles.clone())
    })?;
    if let Some(updated) = next {
        save_entry(cx, &cfg.file, updated)?;
    }
    Ok(())
}

fn update_vehicles_metas(
    cfg: &PopVehiclesConfig,
    car_ids: &HashSet<String>,
    sources: &VehicleSources,
    few: bool,
    cx: &mut Ctx<'_, '_>,
) -> Result<()> {
    // As in 1.2.2, police cars other than the vanilla patrol ones get the ambient fix too.
    let cop_ids: HashSet<String> = cfg
        .dispatch
        .iter()
        .flat_map(|d| &d.cops)
        .filter(|id| !VANILLA_COPS.contains(&id.as_str()))
        .cloned()
        .collect();
    let mut seen = HashSet::new();
    let mut metas = BTreeMap::new();
    for path in cx.list_paths("update.rpf", "update.rpf/") {
        if is_vehicles_meta_path(&path) && cx.has_original(&path)? && !cx.is_staged(&path)? {
            let content = text::latin1(&cx.read(&path)?);
            metas.insert(path, content);
        }
    }
    for (path, content) in metas {
        if let Some(next) = fix_ambient_meta(&content, car_ids, &cop_ids, few, &mut seen) {
            cx.edit(&path, text::encode_latin1(&next))?;
        }
    }
    let dlc_packs: BTreeSet<&str> = car_ids
        .iter()
        .chain(&cop_ids)
        .filter(|id| !seen.contains(*id))
        .filter_map(|id| sources.routes.get(id).map(String::as_str))
        .collect();
    let mut mounts = BTreeSet::new();
    for pack in dlc_packs {
        let Some(dir) = cfg.data.as_deref() else {
            continue;
        };
        let file = dir.join("vehicles").join(pack).join("vehicles.meta");
        if !file.is_file() {
            continue;
        }
        let raw = fs::read(&file).map_err(|source| Error::File {
            path: file.display().to_string(),
            source,
        })?;
        let content = text::latin1(&raw);
        if let Some(next) = fix_ambient_meta(&content, car_ids, &cop_ids, few, &mut seen) {
            let target =
                format!("update.rpf/dlc_patch/{pack}/common/data/levels/gta5/vehicles.meta");
            save_entry(cx, &target, text::encode_latin1(&next))?;
            mounts.insert(pack);
        }
    }
    for pack in mounts {
        mount_dlc_patch(pack, cx)?;
    }
    Ok(())
}

fn update_dispatch(dispatch: Option<&DispatchSpec>, cx: &mut Ctx<'_, '_>) -> Result<()> {
    let Some(dispatch) = dispatch else {
        return Ok(());
    };
    let Some(raw) = read_optional(cx, DISPATCH_META)? else {
        return Err(Error::Invalid(format!("车流：找不到 {DISPATCH_META}")));
    };
    let sets: HashSet<String> = dispatch.police_sets.iter().cloned().collect();
    let current = text::latin1(&raw);
    let next = patch_cops_dispatch(&current, &dispatch.cops, &sets);
    if next != current {
        save_entry(cx, DISPATCH_META, text::encode_latin1(&next))?;
    }
    Ok(())
}

fn load_vehicle_sources(data_dir: Option<&Path>) -> Result<VehicleSources> {
    let Some(dir) = data_dir else {
        return Ok(VehicleSources::default());
    };
    let path = dir.join("vehicles-sources.json");
    if !path.is_file() {
        return Ok(VehicleSources::default());
    }
    let raw = fs::read_to_string(&path).map_err(|source| Error::File {
        path: path.display().to_string(),
        source,
    })?;
    serde_json::from_str(&raw)
        .map_err(|e| Error::Invalid(format!("读取 vehicles-sources.json 失败：{e}")))
}
