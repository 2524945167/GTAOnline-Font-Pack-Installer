use std::{
    fmt, fs,
    io::ErrorKind,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use file_id::{FileId, get_low_res_file_id};
use serde::{Deserialize, Serialize};

use super::BaselineError;

/// Legacy file stamp `{ size, mtimeMs }` matching Node `Lt` / `Cr`.
/// Used in `state.json` (`game`, `backup`, `installedStamp`) for bidirectional compatibility.
/// `mtime_ms` strictly uses integer floor truncation, never rounding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStamp {
    pub size: u64,
    pub mtime_ms: u64,
}

impl FileStamp {
    /// Captures `{ size, floor(mtimeMs) }` from disk metadata.
    pub fn from_path(path: &Path) -> Result<Self, BaselineError> {
        let meta = fs::metadata(path).map_err(|source| BaselineError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(Self::from_metadata(&meta))
    }

    /// Captures `{ size, floor(mtimeMs) }` from already-fetched metadata.
    pub fn from_metadata(meta: &fs::Metadata) -> Self {
        let mtime_ms = meta.modified().ok().map_or(0, floor_unix_millis);
        Self {
            size: meta.len(),
            mtime_ms,
        }
    }

    pub fn matches(self, other: Self) -> bool {
        self.size == other.size && self.mtime_ms == other.mtime_ms
    }
}

/// Floors a `SystemTime` to whole Unix epoch milliseconds (matching `Math.floor(stat.mtimeMs)`).
pub fn floor_unix_millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Modern high-resolution file identity `size:mtimeNs:ctimeNs:ino` (`installFileStamp191`).
/// Used in `installCache` and `validate_font_baseline` to detect sub-millisecond edits or inode swaps.
/// Note: on Windows under `#![forbid(unsafe_code)]`, `ctime_ns` uses `Metadata::created()` because
/// safe std does not expose NTFS `ChangeTime`; `size`, `mtime_ns`, and `ino` match Node directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileIdentity {
    pub size: u64,
    pub mtime_ns: u128,
    pub ctime_ns: u128,
    pub ino: u64,
}

impl FileIdentity {
    /// Reads the identity of a regular file, returning `Ok(None)` if missing or not a file.
    pub fn from_path(path: &Path) -> Result<Option<Self>, BaselineError> {
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(None);
            }
            Err(source) => {
                return Err(BaselineError::Io {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        if !meta.is_file() {
            return Ok(None);
        }
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        let ctime_ns = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(mtime_ns, |d| d.as_nanos());
        let ino = read_inode(path);
        Ok(Some(Self {
            size: meta.len(),
            mtime_ns,
            ctime_ns,
            ino,
        }))
    }

    /// Formats as `"size:mtimeNs:ctimeNs:ino"` matching `installFileStamp191`.
    pub fn to_stamp_string(self) -> String {
        self.to_string()
    }

    /// Parses a `"size:mtimeNs:ctimeNs:ino"` string.
    pub fn parse(raw: &str) -> Option<Self> {
        let mut parts = raw.split(':');
        let size = parts.next()?.parse::<u64>().ok()?;
        let mtime_ns = parts.next()?.parse::<u128>().ok()?;
        let ctime_ns = parts.next()?.parse::<u128>().ok()?;
        let ino = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            size,
            mtime_ns,
            ctime_ns,
            ino,
        })
    }
}

impl fmt::Display for FileIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}:{}",
            self.size, self.mtime_ns, self.ctime_ns, self.ino
        )
    }
}

fn read_inode(path: &Path) -> u64 {
    match get_low_res_file_id(path) {
        Ok(FileId::Inode { inode_number, .. }) => inode_number,
        Ok(FileId::HighRes { file_id, .. }) => file_id as u64,
        _ => 0,
    }
}
