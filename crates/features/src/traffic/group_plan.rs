//! Road/big/cycle population group definitions and 512-model slicing helpers for `popVehicles`.

use std::collections::HashSet;

use super::catalog::joaat_lower;

pub const GROUP_CAP: usize = 512;
pub const FEW_THRESHOLD: usize = 10;

const TRAFFIC_ROAD_GROUPS: &[&str] = &[
    "VEH_POOR",
    "VEH_MID",
    "VEH_RICH",
    "VEH_HAULAGE",
    "VEH_UTILITY",
    "VEH_FREEWAY",
    "VEH_LARGE_CITY",
    "VEH_COUNTRYSIDE_OFFROAD",
    "VEH_COUNTRYSIDE_ONROAD",
    "VEH_BIKES",
    "VEH_SALT",
];
const TRAFFIC_EXTRA_GROUPS: &[u32] = &[0x57f1_1b8b, 0xeb1f_d9e9];
const TRAFFIC_CYCLE_HASHES: &[u32] = &[0x52b7_bd55, 0xd5e1_0c71];
const TRAFFIC_CYCLE_NAMES: &[&str] = &["VEH_BEACH_BIKE", "VEH_BEACH_BIKE_MP"];
const TRAFFIC_BIG_GROUPS: &[&str] = &["VEH_LARGE_CITY", "VEH_HAULAGE", "VEH_UTILITY"];
const TRAFFIC_BIG_EXTRA_GROUPS: &[&str] = &["VEH_COUNTRYSIDE_OFFROAD", "VEH_RICH"];

pub struct GroupSets {
    pub road: HashSet<u32>,
    pub big: HashSet<u32>,
    pub cycle: HashSet<u32>,
}

impl GroupSets {
    pub fn build(few: bool) -> Self {
        let mut road = HashSet::new();
        for &name in TRAFFIC_ROAD_GROUPS {
            road.insert(joaat_lower(name));
            road.insert(joaat_lower(&format!("{name}_MP")));
        }
        for &hash in TRAFFIC_EXTRA_GROUPS {
            road.insert(hash);
        }

        let mut big = HashSet::new();
        for &name in
            TRAFFIC_BIG_GROUPS
                .iter()
                .chain(if few { TRAFFIC_BIG_EXTRA_GROUPS } else { &[] })
        {
            big.insert(joaat_lower(name));
            big.insert(joaat_lower(&format!("{name}_MP")));
        }

        let mut cycle: HashSet<u32> = TRAFFIC_CYCLE_HASHES.iter().copied().collect();
        for &name in TRAFFIC_CYCLE_NAMES {
            cycle.insert(joaat_lower(name));
        }
        Self { road, big, cycle }
    }
}

pub fn pick_slice(list: &[u32], group_index: usize) -> Vec<u32> {
    if list.len() <= GROUP_CAP {
        return list.to_vec();
    }
    let start = (group_index * GROUP_CAP) % list.len();
    let mut out = Vec::with_capacity(GROUP_CAP);
    let first_take = (list.len() - start).min(GROUP_CAP);
    out.extend_from_slice(&list[start..start + first_take]);
    if out.len() < GROUP_CAP {
        out.extend_from_slice(&list[..GROUP_CAP - out.len()]);
    }
    out
}

pub fn is_vehicles_meta_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("update.rpf/") else {
        return false;
    };
    if rest == "common/data/levels/gta5/vehicles.meta" {
        return true;
    }
    if let Some(after_dlc) = rest.strip_prefix("dlc_patch/")
        && let Some((pack, tail)) = after_dlc.split_once('/')
    {
        return !pack.is_empty() && tail == "common/data/levels/gta5/vehicles.meta";
    }
    false
}
