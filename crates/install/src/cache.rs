//! Content-addressed disk cache under `backup/cache/` with PID-temp atomic writes and LRU pruning.
//! Kept in `install` rather than `engine` so `engine` stays stateless with respect to `home/backup/`.

use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

use sha2::{Digest, Sha256};

use crate::error::InstallError;

/// Default maximum disk budget for `backup/cache/` (2 GiB, matching Node `ui`).
pub const DEFAULT_CACHE_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Summary statistics returned by `DiskCache::prune`.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub bytes: u64,
}

/// Content-derived disk cache storing intermediate build artifacts in `backup/cache/`.
pub struct DiskCache {
    dir: PathBuf,
    max_bytes: u64,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl DiskCache {
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self::with_max_bytes(dir, DEFAULT_CACHE_MAX_BYTES)
    }

    #[must_use]
    pub fn with_max_bytes(dir: PathBuf, max_bytes: u64) -> Self {
        Self {
            dir,
            max_bytes,
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Computes a deterministic SHA-256 hex cache key from length-prefixed byte slices.
    #[must_use]
    pub fn content_key(parts: &[&[u8]]) -> String {
        let mut hasher = Sha256::new();
        for part in parts {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part);
        }
        let digest: [u8; 32] = hasher.finalize().into();
        digest.iter().fold(String::with_capacity(64), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
    }

    /// Reads a cached entry if present and touches its mtime for LRU retention.
    pub fn get(&self, key: &str) -> Result<Option<Vec<u8>>, InstallError> {
        let path = self.entry_path(key)?;
        match fs::read(&path) {
            Ok(bytes) => {
                touch_mtime(&path);
                self.hits.fetch_add(1, Ordering::Relaxed);
                Ok(Some(bytes))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.misses.fetch_add(1, Ordering::Relaxed);
                Ok(None)
            }
            Err(source) => Err(InstallError::Io { path, source }),
        }
    }

    /// Stores bytes atomically via `<key>.<pid>.tmp` + rename (`Ln` in Node).
    pub fn put(&self, key: &str, bytes: &[u8]) -> Result<PathBuf, InstallError> {
        let dest = self.entry_path(key)?;
        fs::create_dir_all(&self.dir).map_err(|source| InstallError::Io {
            path: self.dir.clone(),
            source,
        })?;
        let tmp = self.dir.join(format!("{key}.{}.tmp", std::process::id()));
        let write_res = (|| -> std::io::Result<()> {
            let mut f = File::create(&tmp)?;
            f.write_all(bytes)?;
            f.flush()?;
            Ok(())
        })();
        if let Err(source) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(InstallError::Io { path: tmp, source });
        }
        if let Err(source) = fs::rename(&tmp, &dest) {
            // Another writer may have placed the identical content-addressed file first.
            if dest.is_file() {
                let _ = fs::remove_file(&tmp);
                return Ok(dest);
            }
            let _ = fs::remove_file(&tmp);
            return Err(InstallError::Io { path: dest, source });
        }
        Ok(dest)
    }

    /// Returns cached bytes for `key`, or computes, stores, and returns them on a miss.
    pub fn get_or_compute<F, E>(&self, key: &str, compute: F) -> Result<Vec<u8>, E>
    where
        F: FnOnce() -> Result<Vec<u8>, E>,
        E: From<InstallError>,
    {
        if let Some(hit) = self.get(key)? {
            return Ok(hit);
        }
        let bytes = compute()?;
        let _ = self.put(key, &bytes);
        Ok(bytes)
    }

    /// Evicts oldest cache entries by mtime until total size fits within `max_bytes` (`ui`).
    pub fn prune(&self) -> Result<CacheStats, InstallError> {
        let mut entries = collect_cache_entries(&self.dir)?;
        let mut total: u64 = entries.iter().map(|e| e.size).sum();
        if total > self.max_bytes {
            entries.sort_by_key(|e| e.mtime);
            for entry in &entries {
                if total <= self.max_bytes {
                    break;
                }
                if fs::remove_file(&entry.path).is_ok() {
                    total = total.saturating_sub(entry.size);
                }
            }
        }
        Ok(CacheStats {
            hits: self.hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            bytes: total,
        })
    }

    fn entry_path(&self, key: &str) -> Result<PathBuf, InstallError> {
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(InstallError::UnsafePath(format!("非法缓存键：{key}")));
        }
        Ok(self.dir.join(key))
    }
}

impl rage::rpf::BlobCache for DiskCache {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        DiskCache::get(self, key).ok().flatten()
    }

    fn put(&self, key: &str, bytes: &[u8]) {
        let _ = DiskCache::put(self, key, bytes);
    }
}

struct CacheFile {
    path: PathBuf,
    size: u64,
    mtime: SystemTime,
}

fn collect_cache_entries(dir: &Path) -> Result<Vec<CacheFile>, InstallError> {
    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(InstallError::Io {
                path: dir.to_path_buf(),
                source,
            });
        }
    };
    let mut out = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().ends_with(".tmp") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        out.push(CacheFile {
            path: entry.path(),
            size: meta.len(),
            mtime: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    Ok(out)
}

fn touch_mtime(path: &Path) {
    if let Ok(file) = OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}
