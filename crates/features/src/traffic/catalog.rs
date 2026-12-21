//! Public data APIs for vehicle, dispatch, DLC presence, and appearance catalogs.
//! Input/output JSON shapes match Node `trafficCatalog191`, `trafficDispatchCatalog191`,
//! `dlcPresence191`, `vehicleCatalogApi191`, and `vehicleAppearanceApi191` 1:1.

use std::{
    fs,
    path::{Path, PathBuf},
};

use engine::kit::{Kit, KitError, ParamType};
use serde_json::Value;

/// Checker for installed DLC packs under `<game_dir>/update/x64/dlcpacks`.
#[derive(Clone, Debug)]
pub struct DlcPresence {
    root: PathBuf,
}

impl DlcPresence {
    /// Returns `true` if `<dlcpacks>/<pack>/dlc.rpf` exists on disk.
    #[must_use]
    pub fn is_present(&self, pack: &str) -> bool {
        self.root.join(pack).join("dlc.rpf").exists()
    }
}

/// Returns `Some(DlcPresence)` when `<game_dir>/update/x64/dlcpacks` exists, or `None` otherwise (`dlcPresence191`).
#[must_use]
pub fn dlc_presence(game_dir: Option<&Path>) -> Option<DlcPresence> {
    let root = game_dir?.join("update").join("x64").join("dlcpacks");
    root.exists().then_some(DlcPresence { root })
}

/// Reads the vehicle catalog JSON declared on the first `vehicles` param of `kit` (`trafficCatalog191`).
pub fn traffic_catalog(kit: &Kit) -> Result<Value, KitError> {
    let param = kit
        .params
        .iter()
        .find(|p| p.param_type == ParamType::Vehicles)
        .ok_or_else(|| KitError::InvalidVehicleList {
            label: kit.id.clone(),
        })?;
    let rel = param
        .catalog
        .as_deref()
        .ok_or_else(|| KitError::InvalidVehicleList {
            label: param.id.clone(),
        })?;
    read_json_file(&kit.dir.join(rel))
}

/// Reads the dispatch vehicle catalog JSON declared on the `cops_list` param of `kit` (`trafficDispatchCatalog191`).
pub fn traffic_dispatch_catalog(kit: &Kit) -> Result<Value, KitError> {
    let param = kit
        .params
        .iter()
        .find(|p| p.id == "cops_list")
        .ok_or_else(|| KitError::InvalidVehicleList {
            label: "cops_list".into(),
        })?;
    let rel = param
        .catalog
        .as_deref()
        .ok_or_else(|| KitError::InvalidVehicleList {
            label: "cops_list".into(),
        })?;
    read_json_file(&kit.dir.join(rel))
}

/// Returns `{classes, reasons, vehicles, defaults, dispatch}` with `missing: true` on uninstalled DLC vehicles (`vehicleCatalogApi191`).
pub fn vehicle_catalog(kits: &[Kit], game_dir: Option<&Path>) -> Result<Value, KitError> {
    let kit = kits
        .iter()
        .find(|k| k.params.iter().any(|p| p.param_type == ParamType::Vehicles))
        .ok_or_else(|| KitError::GeneratorFailed {
            generator: "trafficCars".into(),
            message: "没有自定义车型组件".into(),
        })?;
    let mut catalog = traffic_catalog(kit)?;
    let dispatch = traffic_dispatch_catalog(kit)?;
    let present = dlc_presence(game_dir);

    let Some(obj) = catalog.as_object_mut() else {
        return Err(KitError::GeneratorFailed {
            generator: "trafficCars".into(),
            message: "车型目录格式无效".into(),
        });
    };
    if let Some(present) = &present
        && let Some(vehicles) = obj.get_mut("vehicles").and_then(Value::as_array_mut)
    {
        for entry in vehicles {
            let missing = entry
                .get("pack")
                .and_then(Value::as_str)
                .is_some_and(|pack| !pack.is_empty() && !present.is_present(pack));
            if missing && let Some(v_obj) = entry.as_object_mut() {
                v_obj.insert("missing".into(), Value::Bool(true));
            }
        }
    }
    obj.insert("dispatch".into(), dispatch);
    Ok(catalog)
}

/// Returns the verbatim vehicle appearance JSON declared on the `vehicleStyles` kit (`vehicleAppearanceApi191`).
pub fn vehicle_appearance(kits: &[Kit]) -> Result<Value, KitError> {
    let kit = kits
        .iter()
        .find(|k| {
            k.params
                .iter()
                .any(|p| p.param_type == ParamType::VehicleStyles)
        })
        .ok_or_else(|| KitError::InvalidVehicleStyles("没有车辆外观组件".into()))?;
    let param = kit
        .params
        .iter()
        .find(|p| p.param_type == ParamType::VehicleStyles)
        .ok_or_else(|| KitError::InvalidVehicleStyles("没有车辆外观组件".into()))?;
    let rel = param
        .appearance
        .as_deref()
        .ok_or_else(|| KitError::InvalidVehicleStyles("缺少 appearance 配置路径".into()))?;
    read_json_file(&kit.dir.join(rel))
}

pub(crate) fn read_json_file(path: &Path) -> Result<Value, KitError> {
    let raw = fs::read_to_string(path).map_err(|source| KitError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_str(&raw).map_err(|source| KitError::Json {
        path: path.to_path_buf(),
        source,
    })
}

/// Lowercased JOAAT hash matching Node `joaat191`.
#[must_use]
pub(crate) fn joaat_lower(text: &str) -> u32 {
    let lower = text.to_ascii_lowercase();
    rage::crypto::joaat(lower.as_bytes())
}
