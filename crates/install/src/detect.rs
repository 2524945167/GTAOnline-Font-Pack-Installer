use std::{collections::BTreeMap, path::Path, sync::Arc};

use engine::baseline::{FileStamp, VANILLA_ASSETS};
use rage::{crypto::NgKeys, rpf::Archive};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::{InstallerState, load_state};

/// Embedded tracking file written at the root of `update.rpf` (`Qn` in Node).
pub const MARKER_NAME: &str = "fontpack-installer.json";

/// Single kit version entry inside `fontpack-installer.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkerKit {
    pub id: String,
    #[serde(default = "default_version")]
    pub version: u64,
}

fn default_version() -> u64 {
    1
}

/// Embedded installation marker payload (`lf` / `m0` in Node).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallMarker {
    pub installer: String,
    pub time: String,
    #[serde(default)]
    pub kits: Vec<MarkerKit>,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
}

/// Overall detected game installation state (`Jn` in Node).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallStatus {
    Missing,
    Vanilla,
    Installer,
    Modified,
}

/// Where `InstallStatus::Installer` metadata came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DetectSource {
    Record,
    Marker,
}

/// Structured detection result matching Node `Jn` / `/api/state.detected`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectedInstall {
    pub status: InstallStatus,
    pub installed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<DetectSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub versions: Option<BTreeMap<String, u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<BTreeMap<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
}

impl DetectedInstall {
    fn simple(status: InstallStatus) -> Self {
        Self {
            status,
            installed: Vec::new(),
            source: None,
            versions: None,
            params: None,
            by: None,
            time: None,
        }
    }
}

/// Reads `fontpack-installer.json` from the root of `update.rpf` via `rage::rpf` (`m0`).
/// Returns `None` if the archive cannot be opened, keys are missing, or the marker is absent/invalid.
pub fn read_install_marker(update_rpf: &Path, keys: Option<Arc<NgKeys>>) -> Option<InstallMarker> {
    let archive = Archive::open_filtered(update_rpf, "update.rpf", keys, |_| false).ok()?;
    let bytes = archive.read(MARKER_NAME).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(trimmed).ok()
}

/// Detects installation status for `game_dir` (`Jn` in Node):
/// 1. Missing `update/update.rpf` -> `Missing`
/// 2. Matching cached `state.game["update.rpf"].vanilla == true` -> `Vanilla`
/// 3. Matching `state.installed` + `installedStamp` (or `game["update.rpf"]` stamp) -> `Installer (Record)`
/// 4. Embedded `fontpack-installer.json` in `update.rpf` -> `Installer (Marker)`
/// 5. Fallback by vanilla `update.rpf` size -> `Vanilla` or `Modified`.
pub fn detect_installation(
    game_dir: &Path,
    backup_dir: &Path,
    state_override: Option<&InstallerState>,
    keys: Option<Arc<NgKeys>>,
) -> DetectedInstall {
    detect_installation_with_marker(game_dir, backup_dir, state_override, |path, _| {
        read_install_marker(path, keys)
    })
}

/// Allows a caller to cache marker reads without caching the state-based detection result.
pub fn detect_installation_with_marker(
    game_dir: &Path,
    backup_dir: &Path,
    state_override: Option<&InstallerState>,
    marker: impl FnOnce(&Path, FileStamp) -> Option<InstallMarker>,
) -> DetectedInstall {
    let update_rpf = VANILLA_ASSETS[0].game_path(game_dir);
    let Ok(current_stamp) = FileStamp::from_path(&update_rpf) else {
        return DetectedInstall::simple(InstallStatus::Missing);
    };

    let owned_state;
    let state = match state_override {
        Some(st) => st,
        None => {
            owned_state = load_state(backup_dir);
            &owned_state
        }
    };

    if let Some(found) = detect_from_state(state, game_dir, current_stamp) {
        return found;
    }

    if let Some(found) = marker(&update_rpf, current_stamp).and_then(detect_from_marker) {
        return found;
    }

    if current_stamp.size == VANILLA_ASSETS[0].size {
        DetectedInstall::simple(InstallStatus::Vanilla)
    } else {
        DetectedInstall::simple(InstallStatus::Modified)
    }
}

fn detect_from_state(
    state: &InstallerState,
    game_dir: &Path,
    current_stamp: FileStamp,
) -> Option<DetectedInstall> {
    let game_rec = state.game.get("update.rpf");
    if let Some(rec) = game_rec
        && rec.vanilla
        && rec.stamp().matches(current_stamp)
        && !has_auxiliary_install(state, game_dir)
    {
        return Some(DetectedInstall::simple(InstallStatus::Vanilla));
    }

    let record_stamp = state
        .installed_stamp
        .or_else(|| game_rec.map(crate::state::GameAssetRecord::stamp));
    if !state.installed.is_empty() && record_stamp.is_some_and(|st| st.matches(current_stamp)) {
        return Some(DetectedInstall {
            status: InstallStatus::Installer,
            installed: state.installed.clone(),
            source: Some(DetectSource::Record),
            versions: Some(state.versions.clone()),
            params: Some(state.params.clone()),
            by: None,
            time: None,
        });
    }
    None
}

fn has_auxiliary_install(state: &InstallerState, game: &Path) -> bool {
    let matches = |name: &str, path: &Path| {
        state.game.get(name).is_some_and(|rec| {
            !rec.vanilla && FileStamp::from_path(path).is_ok_and(|stamp| stamp.matches(rec.stamp()))
        })
    };
    !state.installed.is_empty()
        && (matches("update2.rpf", &VANILLA_ASSETS[1].game_path(game))
            || state
                .archive_backups
                .keys()
                .any(|name| matches(name, &game.join(name))))
}

fn detect_from_marker(marker: InstallMarker) -> Option<DetectedInstall> {
    if marker.kits.is_empty() {
        return None;
    }
    let installed = marker.kits.iter().map(|k| k.id.clone()).collect();
    let versions = marker
        .kits
        .iter()
        .map(|k| (k.id.clone(), k.version))
        .collect();
    Some(DetectedInstall {
        status: InstallStatus::Installer,
        installed,
        source: Some(DetectSource::Marker),
        versions: Some(versions),
        params: Some(marker.params),
        by: Some(marker.installer),
        time: Some(marker.time),
    })
}
