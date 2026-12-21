use std::{
    ffi::OsString,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::error::InstallError;

/// Writes JSON durably via `<path>.tmp` + `fsync` + atomic `rename` (`writeJsonDurably191`).
pub fn write_json_durably<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
    pretty: bool,
) -> Result<(), InstallError> {
    let bytes = if pretty {
        let mut s = serde_json::to_string_pretty(value).map_err(|source| InstallError::Json {
            path: path.to_path_buf(),
            source,
        })?;
        s.push('\n');
        s.into_bytes()
    } else {
        serde_json::to_vec(value).map_err(|source| InstallError::Json {
            path: path.to_path_buf(),
            source,
        })?
    };
    write_bytes_durably(path, &bytes)
}

/// Writes raw bytes durably via temporary file, `sync_all`, and rename.
pub fn write_bytes_durably(path: &Path, bytes: &[u8]) -> Result<(), InstallError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| InstallError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let tmp = append_suffix(path, ".tmp");
    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(InstallError::Io { path: tmp, source });
    }
    fs::rename(&tmp, path).map_err(|source| {
        let _ = fs::remove_file(&tmp);
        InstallError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}

/// Writes UTF-8 text atomically via `<path>.<pid>.tmp` and rename (matching `setLanguage191`).
pub(crate) fn write_text_atomic(path: &Path, content: &str) -> Result<(), InstallError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| InstallError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let tmp = append_suffix(path, &format!(".{}.tmp", std::process::id()));
    fs::write(&tmp, content.as_bytes()).map_err(|source| InstallError::Io {
        path: tmp.clone(),
        source,
    })?;
    fs::rename(&tmp, path).map_err(|source| {
        let _ = fs::remove_file(&tmp);
        InstallError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}
