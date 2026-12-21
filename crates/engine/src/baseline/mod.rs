//! Shared game build metadata, file stamps, streaming SHA-256 hashing, and font baseline checks.

mod stamp;

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use sha2::{Digest, Sha256};
use thiserror::Error;

pub use stamp::{FileIdentity, FileStamp, floor_unix_millis};

const HASH_BUF_SIZE: usize = 4 * 1024 * 1024;

/// Known GTA V Enhanced game build number matching Node `Wn`.
pub const GAME_BUILD: &str = "1158";

/// Errors produced by file stamping, streaming SHA-256 hashing, and font baseline checks.
#[derive(Debug, Error)]
pub enum BaselineError {
    #[error("文件读写失败（{path}）：{source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("自定义字体需要构建号 {build} 的原版 update.rpf 备份")]
    FontBaselineMissing { build: &'static str },

    #[error("自定义字体：原版 update.rpf 备份与构建号 {build} 不匹配")]
    FontBaselineMismatch { build: &'static str },

    #[error("原版校验线程异常：{0}")]
    WorkerJoin(String),
}

/// Static definition of a baseline vanilla game asset (`mo` + `Ur` in Node).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VanillaAsset {
    pub name: &'static str,
    pub game_rel: &'static [&'static str],
    pub size: u64,
    pub sha256: &'static str,
}

impl VanillaAsset {
    pub fn game_path(self, game_dir: &Path) -> PathBuf {
        let mut out = game_dir.to_path_buf();
        for seg in self.game_rel {
            out.push(seg);
        }
        out
    }

    pub fn game_rel_display(self) -> String {
        self.game_rel.join("\\")
    }
}

/// The three baseline assets for build 1158 matching Node `mo` / `Ur`.
pub const VANILLA_ASSETS: [VanillaAsset; 3] = [
    VanillaAsset {
        name: "update.rpf",
        game_rel: &["update", "update.rpf"],
        size: 3_122_239_488,
        sha256: "c3a68386a7d067772d6d6038ac505040e7280640205b230fdc1f829567cec913",
    },
    VanillaAsset {
        name: "update2.rpf",
        game_rel: &["update", "update2.rpf"],
        size: 656_195_584,
        sha256: "5b6aad29f659c82f7e2d821a4b82ab267274dc08a8e01cab50fd4a6860da2e63",
    },
    VanillaAsset {
        name: "rpf.cache",
        game_rel: &["rpf.cache"],
        size: 16_129_206,
        sha256: "a71d4f9755ff26a6b2c8e04696bf78c4a5dd8ac88a9275072470bd98967f6845",
    },
];

/// Streams a file in 4 MiB chunks and returns its lowercase hex SHA-256 (`Jr`).
pub fn hash_file_sha256(
    path: &Path,
    on_progress: Option<&dyn Fn(u64, u64)>,
) -> Result<String, BaselineError> {
    let mut file = File::open(path).map_err(|source| BaselineError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let total = file
        .metadata()
        .map_err(|source| BaselineError::Io {
            path: path.to_path_buf(),
            source,
        })?
        .len();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUF_SIZE];
    let mut done = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|source| BaselineError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        done += n as u64;
        if let Some(cb) = on_progress {
            cb(done, total);
        }
    }
    Ok(bytes_to_hex(&hasher.finalize()))
}

/// Computes SHA-256 digests for multiple files concurrently across OS threads.
pub fn hash_files_parallel(paths: &[PathBuf]) -> Result<Vec<String>, BaselineError> {
    thread::scope(|scope| {
        let handles: Vec<_> = paths
            .iter()
            .map(|p| scope.spawn(move || hash_file_sha256(p, None)))
            .collect();
        let mut results = Vec::with_capacity(handles.len());
        for handle in handles {
            let digest = handle
                .join()
                .map_err(|_| BaselineError::WorkerJoin("SHA-256 计算线程崩溃".to_string()))??;
            results.push(digest);
        }
        Ok(results)
    })
}

/// Process-local cache for `validate_font_baseline` (`fontCustomBaseline191`).
#[derive(Default)]
pub struct FontBaselineCache {
    verified_key: Mutex<Option<String>>,
}

/// Verifies `backup_dir/update.rpf` matches the build 1158 vanilla archive (`validateFontBaseline191`).
/// Caches positive results by `(path, FileIdentity)` and re-checks `FileIdentity` after hashing.
pub fn validate_font_baseline(
    backup_dir: &Path,
    cache: Option<&FontBaselineCache>,
) -> Result<(), BaselineError> {
    let expected = VANILLA_ASSETS[0];
    let file = backup_dir.join(expected.name);
    let Some(stamp) = FileIdentity::from_path(&file)? else {
        return Err(BaselineError::FontBaselineMissing { build: GAME_BUILD });
    };
    if stamp.size != expected.size {
        return Err(BaselineError::FontBaselineMissing { build: GAME_BUILD });
    }
    let cache_key = format!("{}|{stamp}", file.display());
    if let Some(slot) = cache
        && let Ok(guard) = slot.verified_key.lock()
        && guard.as_deref() == Some(cache_key.as_str())
    {
        return Ok(());
    }

    let digest = hash_file_sha256(&file, None)?;
    let after = FileIdentity::from_path(&file)?;
    if digest != expected.sha256 || after != Some(stamp) {
        return Err(BaselineError::FontBaselineMismatch { build: GAME_BUILD });
    }
    if let Some(slot) = cache
        && let Ok(mut guard) = slot.verified_key.lock()
    {
        *guard = Some(cache_key);
    }
    Ok(())
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
