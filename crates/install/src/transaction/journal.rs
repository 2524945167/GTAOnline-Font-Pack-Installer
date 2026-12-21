//! Crash-recovery journal (`backup/incremental/journal.json`) and `backup/update-layout.json`
//! bidirectionally compatible with the frozen Node installer (`recoverIncremental191`).

use std::{
    collections::BTreeMap,
    fs::{self, File, FileTimes, OpenOptions},
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use engine::baseline::FileIdentity;
use rage::rpf::{ArchiveSnapshot, JournalSnapshot, TopEntryLayout};
use serde::{Deserialize, Serialize};

use crate::{error::InstallError, io::write_json_durably};

/// Current `update-layout.json` schema version matching Node `updateLayoutVersion191`.
pub const UPDATE_LAYOUT_VERSION: u32 = 1;

const UPDATE_LAYOUT_FILE: &str = "update-layout.json";
const INCREMENTAL_DIR: &str = "incremental";
const JOURNAL_FILE: &str = "journal.json";
const JOURNAL_RPF_CACHE: &str = "rpf.cache";

/// `rpfCache` sub-record inside `backup/incremental/journal.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalRpfCache {
    pub target: String,
    pub copy: String,
    pub atime_ms: f64,
    pub mtime_ms: f64,
}

/// On-disk JSON format of `backup/incremental/journal.json` (1:1 with Node).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncrementalJournal {
    pub target: String,
    pub size: u64,
    pub atime_ms: f64,
    pub mtime_ms: f64,
    pub head: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpf_cache: Option<JournalRpfCache>,
}

/// On-disk JSON format of `backup/update-layout.json` (1:1 with Node).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLayoutFile {
    pub version: u32,
    pub backup: String,
    pub size: u64,
    pub hdr_len: usize,
    pub toc_sha: String,
    pub entries: BTreeMap<String, (u64, u64, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
}

impl UpdateLayoutFile {
    #[must_use]
    pub fn from_snapshot(
        backup_identity: String,
        snapshot: &ArchiveSnapshot,
        stamp: Option<String>,
    ) -> Self {
        let entries = snapshot
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), (v.offset, v.length, v.identity.clone())))
            .collect();
        Self {
            version: UPDATE_LAYOUT_VERSION,
            backup: backup_identity,
            size: snapshot.size,
            hdr_len: snapshot.hdr_len,
            toc_sha: snapshot.toc_sha.clone(),
            entries,
            stamp,
        }
    }

    #[must_use]
    pub fn to_snapshot(&self) -> ArchiveSnapshot {
        let entries = self
            .entries
            .iter()
            .map(|(k, (offset, length, identity))| {
                (
                    k.clone(),
                    TopEntryLayout {
                        offset: *offset,
                        length: *length,
                        identity: identity.clone(),
                    },
                )
            })
            .collect();
        ArchiveSnapshot {
            size: self.size,
            hdr_len: self.hdr_len,
            toc_sha: self.toc_sha.clone(),
            entries,
        }
    }
}

#[must_use]
pub fn journal_path(backup_dir: &Path) -> PathBuf {
    backup_dir.join(INCREMENTAL_DIR).join(JOURNAL_FILE)
}

#[must_use]
pub fn layout_path(backup_dir: &Path) -> PathBuf {
    backup_dir.join(UPDATE_LAYOUT_FILE)
}

/// Persists `backup/incremental/journal.json` durably before mutating `update.rpf`.
pub fn write_incremental_journal(
    backup_dir: &Path,
    target: &Path,
    snap: &JournalSnapshot,
) -> Result<(), InstallError> {
    let journal = IncrementalJournal {
        target: target.to_string_lossy().into_owned(),
        size: snap.size,
        atime_ms: snap.atime_ms,
        mtime_ms: snap.mtime_ms,
        head: BASE64.encode(&snap.head),
        rpf_cache: None,
    };
    write_json_durably(&journal_path(backup_dir), &journal, false)
}

/// Copies the current game `rpf.cache` into `backup/incremental/rpf.cache` and records it in the journal.
pub fn keep_rpf_cache(backup_dir: &Path, game_cache: &Path) -> Result<(), InstallError> {
    let jpath = journal_path(backup_dir);
    let raw = fs::read_to_string(&jpath).map_err(|source| InstallError::Io {
        path: jpath.clone(),
        source,
    })?;
    let mut journal: IncrementalJournal =
        serde_json::from_str(&raw).map_err(|source| InstallError::Json {
            path: jpath.clone(),
            source,
        })?;
    let stat = fs::metadata(game_cache).map_err(|source| InstallError::Io {
        path: game_cache.to_path_buf(),
        source,
    })?;
    let copy_path = backup_dir.join(INCREMENTAL_DIR).join(JOURNAL_RPF_CACHE);
    fs::copy(game_cache, &copy_path).map_err(|source| InstallError::Io {
        path: copy_path.clone(),
        source,
    })?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&copy_path)
        .map_err(|source| InstallError::Io {
            path: copy_path.clone(),
            source,
        })?;
    file.sync_all().map_err(|source| InstallError::Io {
        path: copy_path.clone(),
        source,
    })?;
    drop(file);
    journal.rpf_cache = Some(JournalRpfCache {
        target: game_cache.to_string_lossy().into_owned(),
        copy: copy_path.to_string_lossy().into_owned(),
        atime_ms: system_time_ms(stat.accessed().ok()),
        mtime_ms: system_time_ms(stat.modified().ok()),
    });
    write_json_durably(&jpath, &journal, false)
}

/// Deletes `journal.json` and the temporary `rpf.cache` copy after a committed incremental install.
pub fn finish_incremental(backup_dir: &Path) {
    let _ = fs::remove_file(journal_path(backup_dir));
    let _ = fs::remove_file(backup_dir.join(INCREMENTAL_DIR).join(JOURNAL_RPF_CACHE));
}

/// Recovers an interrupted incremental write by restoring the saved header, truncating the tail,
/// restoring `rpf.cache` if snapshotted, and restoring file timestamps (`recoverIncremental191`).
pub fn recover_incremental(backup_dir: &Path) -> Result<bool, InstallError> {
    let jpath = journal_path(backup_dir);
    if !jpath.is_file() {
        return Ok(false);
    }
    let raw = fs::read_to_string(&jpath).map_err(|source| InstallError::Io {
        path: jpath.clone(),
        source,
    })?;
    let journal: IncrementalJournal =
        serde_json::from_str(&raw).map_err(|source| InstallError::Json {
            path: jpath.clone(),
            source,
        })?;
    let _ = fs::remove_file(layout_path(backup_dir));

    let head = BASE64
        .decode(journal.head.trim())
        .map_err(|e| InstallError::JournalRecovery(format!("无效的头部快照：{e}")))?;
    let target = PathBuf::from(&journal.target);
    restore_target_archive(
        &target,
        &head,
        journal.size,
        journal.atime_ms,
        journal.mtime_ms,
    )?;

    if let Some(cache) = &journal.rpf_cache {
        let copy = PathBuf::from(&cache.copy);
        let dst = PathBuf::from(&cache.target);
        if copy.is_file() {
            restore_cached_file(&copy, &dst, cache.atime_ms, cache.mtime_ms)?;
        }
    }
    finish_incremental(backup_dir);
    Ok(true)
}

/// Loads `backup/update-layout.json` and validates its backup and game-file stamps.
pub fn load_valid_update_layout(
    backup_dir: &Path,
    backup_identity: &str,
    game_update: &Path,
) -> Result<ArchiveSnapshot, String> {
    let path = layout_path(backup_dir);
    let raw =
        fs::read_to_string(&path).map_err(|_| "no layout from the previous install".to_owned())?;
    let layout: UpdateLayoutFile =
        serde_json::from_str(&raw).map_err(|_| "no layout from the previous install".to_owned())?;
    if layout.version != UPDATE_LAYOUT_VERSION || layout.backup != backup_identity {
        return Err("layout format or vanilla backup changed".into());
    }
    let current = FileIdentity::from_path(game_update)
        .ok()
        .flatten()
        .map(FileIdentity::to_stamp_string);
    if layout.stamp.is_none() || current != layout.stamp {
        return Err("game update.rpf changed since the last install".into());
    }
    Ok(layout.to_snapshot())
}

/// Saves `backup/update-layout.json` durably with the final committed `game_update` identity stamp.
pub fn save_update_layout(
    backup_dir: &Path,
    backup_identity: String,
    snapshot: &ArchiveSnapshot,
    game_update: &Path,
) -> Result<(), InstallError> {
    let stamp = FileIdentity::from_path(game_update)?
        .map(FileIdentity::to_stamp_string)
        .ok_or_else(|| InstallError::MissingGameFile(game_update.display().to_string()))?;
    let file = UpdateLayoutFile::from_snapshot(backup_identity, snapshot, Some(stamp));
    write_json_durably(&layout_path(backup_dir), &file, false)
}

/// Removes `backup/update-layout.json` if present.
pub fn remove_update_layout(backup_dir: &Path) {
    let _ = fs::remove_file(layout_path(backup_dir));
}

fn restore_target_archive(
    target: &Path,
    head: &[u8],
    size: u64,
    atime_ms: f64,
    mtime_ms: f64,
) -> Result<(), InstallError> {
    let was_ro = clear_readonly(target);
    let res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new().read(true).write(true).open(target)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(head)?;
        file.set_len(size)?;
        file.sync_all()?;
        let _ = apply_file_times(&file, atime_ms, mtime_ms);
        Ok(())
    })();
    if was_ro {
        set_readonly(target, true);
    }
    res.map_err(|source| InstallError::Io {
        path: target.to_path_buf(),
        source,
    })
}

fn restore_cached_file(
    copy: &Path,
    target: &Path,
    atime_ms: f64,
    mtime_ms: f64,
) -> Result<(), InstallError> {
    let was_ro = clear_readonly(target);
    let res = fs::copy(copy, target).map_err(|source| InstallError::Io {
        path: target.to_path_buf(),
        source,
    });
    if res.is_ok()
        && let Ok(file) = OpenOptions::new().write(true).open(target)
    {
        let _ = apply_file_times(&file, atime_ms, mtime_ms);
    }
    if was_ro {
        set_readonly(target, true);
    }
    res.map(|_| ())
}

fn apply_file_times(file: &File, atime_ms: f64, mtime_ms: f64) -> std::io::Result<()> {
    let mut times = FileTimes::new();
    if let Some(at) = ms_to_system_time(atime_ms) {
        times = times.set_accessed(at);
    }
    if let Some(mt) = ms_to_system_time(mtime_ms) {
        times = times.set_modified(mt);
    }
    file.set_times(times)
}

fn ms_to_system_time(ms: f64) -> Option<SystemTime> {
    if !ms.is_finite() || ms < 0.0 {
        return None;
    }
    let nanos = (ms * 1_000_000.0).round() as u128;
    let secs = u64::try_from(nanos / 1_000_000_000).ok()?;
    let sub_nanos = (nanos % 1_000_000_000) as u32;
    UNIX_EPOCH.checked_add(Duration::new(secs, sub_nanos))
}

fn system_time_ms(time: Option<SystemTime>) -> f64 {
    time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

// Windows-only installer clearing the DOS read-only attribute before replacing a game file.
#[allow(clippy::permissions_set_readonly_false)]
pub(crate) fn clear_readonly(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let mut perms = meta.permissions();
    if !perms.readonly() {
        return false;
    }
    perms.set_readonly(false);
    let _ = fs::set_permissions(path, perms);
    true
}

pub(crate) fn set_readonly(path: &Path, readonly: bool) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_readonly(readonly);
        let _ = fs::set_permissions(path, perms);
    }
}
