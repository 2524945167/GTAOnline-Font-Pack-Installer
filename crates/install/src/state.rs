use std::{collections::BTreeMap, fs, path::Path};

use engine::baseline::FileStamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{error::InstallError, io::write_json_durably};

/// Cached vanilla verification record for a single game archive in `state.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameAssetRecord {
    pub size: u64,
    pub mtime_ms: u64,
    pub vanilla: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl GameAssetRecord {
    pub fn stamp(&self) -> FileStamp {
        FileStamp {
            size: self.size,
            mtime_ms: self.mtime_ms,
        }
    }

    pub fn from_stamp(stamp: FileStamp, vanilla: bool) -> Self {
        Self {
            size: stamp.size,
            mtime_ms: stamp.mtime_ms,
            vanilla,
            extra: BTreeMap::new(),
        }
    }
}

/// Loose root-file tracking state (`root: { files, backed, absent }`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootManagedState {
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub backed: Vec<String>,
    #[serde(default)]
    pub absent: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Cached `update2.rpf` reuse entry inside `installCache`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Update2CacheRecord {
    pub key: String,
    pub stamp: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Whole-install reuse fingerprint persisted inside `state.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallCacheState {
    pub inputs_key: String,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub update2: Option<Update2CacheRecord>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExeCacheRecord {
    pub path: String,
    pub identity: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveRecord {
    pub path: String,
    pub stamp: String,
    pub base: String,
    #[serde(with = "EntryProvenanceJson")]
    pub entries: rage::rpf::EntryProvenance,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "rage::rpf::EntryProvenance")]
struct EntryProvenanceJson {
    owned: BTreeMap<String, String>,
    preserved: std::collections::BTreeSet<String>,
    removed: std::collections::BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveBackup {
    pub stamp: FileStamp,
    pub sha256: String,
}

/// Persistent `backup/state.json` structure bidirectionally compatible with Node `bt`/`Ir`.
/// Unknown top-level and nested keys are preserved verbatim via `#[serde(flatten)]`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<ExeCacheRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub base_vanilla: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub archives: BTreeMap<String, ArchiveRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pending_archives: BTreeMap<String, ArchiveRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub game: BTreeMap<String, GameAssetRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub backup: BTreeMap<String, FileStamp>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub archive_backups: BTreeMap<String, ArchiveBackup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<RootManagedState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub installed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_stamp: Option<FileStamp>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_cache: Option<InstallCacheState>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl InstallerState {
    pub fn base_is_vanilla(&self, name: &str) -> bool {
        self.base_vanilla.get(name).copied().unwrap_or(true)
    }
}

/// Reads `backup_dir/state.json`, returning an empty default state on any I/O or JSON error (`bt`).
pub fn load_state(backup_dir: &Path) -> InstallerState {
    let path = backup_dir.join("state.json");
    load_state_file(&path)
}

/// Reads a specific `state.json` file, returning an empty default state on failure.
pub fn load_state_file(path: &Path) -> InstallerState {
    let Ok(raw) = fs::read_to_string(path) else {
        return InstallerState::default();
    };
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    serde_json::from_str(trimmed).unwrap_or_default()
}

/// Writes `backup_dir/state.json` as 2-space formatted JSON (`Ir`), using durable temp+fsync+rename.
pub fn save_state(backup_dir: &Path, state: &InstallerState) -> Result<(), InstallError> {
    let path = backup_dir.join("state.json");
    write_json_durably(&path, state, true)
}
