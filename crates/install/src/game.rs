use std::{
    fs,
    path::{Path, PathBuf},
};

use engine::baseline::GAME_BUILD;

use crate::{baseline::hash_file_sha256, error::InstallError, state::InstallerState};

/// Main executable file name matching Node `Ke.name`.
pub const GAME_EXE_NAME: &str = "GTA5_Enhanced.exe";

/// Expected byte length of build 1158 `GTA5_Enhanced.exe` matching Node `Ke.size`.
pub const GAME_EXE_SIZE: u64 = 55_819_384;

/// Known SHA-256 digests of build 1158 `GTA5_Enhanced.exe` matching Node `Ke.sha`.
pub const GAME_EXE_SHAS: &[&str] = &[
    "69da07ff67d05e9ded11289e597e8b8dc5855b0a429c085f37d148dc267cb2c5",
    "b48e80f5fc899eb89e5dcc9f3b68e9551cc8dcfac78b2a940b207e569e9987ea",
];

const STEAM_GAME_SUBDIR: &str = r"steamapps\common\Grand Theft Auto V Enhanced";

/// Result of checking `GTA5_Enhanced.exe` against known build metadata (`rf`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExeCheckResult {
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
    pub matched: bool,
    pub warning: Option<String>,
}

/// Normalizes a user-supplied directory or `GTA5_Enhanced.exe` file path to the game directory.
pub fn normalize_game_dir(input: &Path) -> Result<PathBuf, InstallError> {
    let candidate = if input.is_file() {
        input
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| n.eq_ignore_ascii_case(GAME_EXE_NAME))
            .and_then(|_| input.parent())
            .map(Path::to_path_buf)
            .ok_or_else(|| InstallError::MissingGameFile(GAME_EXE_NAME.to_string()))?
    } else {
        input.to_path_buf()
    };

    if has_game_exe(&candidate) {
        Ok(candidate)
    } else {
        Err(InstallError::MissingGameFile(GAME_EXE_NAME.to_string()))
    }
}

/// Checks whether `dir` contains `GTA5_Enhanced.exe`.
pub fn has_game_exe(dir: &Path) -> bool {
    dir.join(GAME_EXE_NAME).is_file()
}

/// Resolves the game directory by precedence: explicit path -> saved `state.gameDir` -> Steam probe.
pub fn resolve_game_dir(explicit: Option<&Path>, state: &InstallerState) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return normalize_game_dir(path).ok();
    }
    if let Some(saved) = state.game_dir.as_deref()
        && let Ok(dir) = normalize_game_dir(Path::new(saved))
    {
        return Some(dir);
    }
    detect_steam_game_dir()
}

/// Probes Steam registry and `libraryfolders.vdf` for GTA V Enhanced (`Xn` in Node).
pub fn detect_steam_game_dir() -> Option<PathBuf> {
    let steam_root = query_steam_path()?;
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    let mut libraries = vec![steam_root];
    if let Ok(vdf) = fs::read_to_string(&vdf_path) {
        libraries.extend(parse_steam_library_paths(&vdf));
    }
    libraries
        .into_iter()
        .map(|lib| lib.join(STEAM_GAME_SUBDIR))
        .find(|candidate| has_game_exe(candidate))
}

/// Parses `"path" "..."` entries from Steam's `libraryfolders.vdf` (unescaping `\\`),
/// matching Node's `/"path"\s+"([^"]+)"/gi` across both single-line and multi-line VDF blocks.
pub fn parse_steam_library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut rest = vdf;
    while let Some(pos) = find_ascii_ci(rest, "\"path\"") {
        rest = &rest[pos + "\"path\"".len()..];
        let trimmed = rest.trim_start();
        if trimmed.len() == rest.len() {
            continue;
        }
        let Some(after_open) = trimmed.strip_prefix('"') else {
            continue;
        };
        let Some(end) = after_open.find('"') else {
            break;
        };
        let unescaped = after_open[..end].replace("\\\\", "\\");
        if !unescaped.is_empty() {
            out.push(PathBuf::from(unescaped));
        }
        rest = &after_open[end + 1..];
    }
    out
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    h.windows(n.len()).position(|w| w.eq_ignore_ascii_case(n))
}

/// Verifies `GTA5_Enhanced.exe` existence, size, and SHA-256 (`rf`).
/// Like Node, a version/hash mismatch logs a warning instead of failing the operation.
pub fn verify_game_exe(
    game_dir: &Path,
    on_progress: Option<&dyn Fn(u64, u64)>,
) -> Result<ExeCheckResult, InstallError> {
    let exe_path = game_dir.join(GAME_EXE_NAME);
    if !exe_path.is_file() {
        return Err(InstallError::MissingGameFile(GAME_EXE_NAME.to_string()));
    }
    let size = fs::metadata(&exe_path)
        .map_err(|source| InstallError::Io {
            path: exe_path.clone(),
            source,
        })?
        .len();
    let sha256 = hash_file_sha256(&exe_path, on_progress)?;
    Ok(exe_result(exe_path, size, sha256))
}

fn exe_result(exe_path: PathBuf, size: u64, sha256: String) -> ExeCheckResult {
    let matched = size == GAME_EXE_SIZE && GAME_EXE_SHAS.contains(&sha256.as_str());
    let warning = (!matched).then(|| {
        format!(
            "[警告] {GAME_EXE_NAME} 与安装器记录的构建号 {GAME_BUILD} 不一致（大小 {size} / 记录 {GAME_EXE_SIZE}），已按“忽略游戏版本限制”继续。若安装后出现异常，请在 Steam 里验证文件完整性后重装，或换回匹配的安装器版本。"
        )
    });
    ExeCheckResult {
        path: exe_path,
        size,
        sha256,
        matched,
        warning,
    }
}

/// Reuses an exe digest only while its path and file identity still match.
pub fn verify_game_exe_cached(
    game_dir: &Path,
    state: &mut crate::state::InstallerState,
) -> Result<ExeCheckResult, InstallError> {
    use engine::baseline::FileIdentity;

    let path = game_dir.join(GAME_EXE_NAME);
    let identity = FileIdentity::from_path(&path)?
        .ok_or_else(|| InstallError::MissingGameFile(GAME_EXE_NAME.into()))?;
    let stamp = identity.to_stamp_string();
    let path_text = path.to_string_lossy();
    if let Some(cached) = &state.exe
        && cached.path == path_text
        && cached.identity == stamp
    {
        return Ok(exe_result(path, identity.size, cached.sha256.clone()));
    }
    let result = verify_game_exe(game_dir, None)?;
    if FileIdentity::from_path(&path)? == Some(identity) {
        state.exe = Some(crate::state::ExeCacheRecord {
            path: path_text.into_owned(),
            identity: stamp,
            sha256: result.sha256.clone(),
        });
    }
    Ok(result)
}

pub fn cached_game_exe_matches(
    exe: &Path,
    identity: &engine::baseline::FileIdentity,
    state: &crate::state::InstallerState,
) -> Option<bool> {
    let record = state.exe.as_ref()?;
    (record.path == exe.to_string_lossy() && record.identity == identity.to_stamp_string())
        .then(|| identity.size == GAME_EXE_SIZE && GAME_EXE_SHAS.contains(&record.sha256.as_str()))
}

#[cfg(windows)]
fn query_steam_path() -> Option<PathBuf> {
    use std::{os::windows::process::CommandExt, process::Command};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text
        .lines()
        .find(|l| l.contains("SteamPath") && l.contains("REG_SZ"))?;
    let idx = line.find("REG_SZ")?;
    let path = line[idx + "REG_SZ".len()..].trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

#[cfg(not(windows))]
fn query_steam_path() -> Option<PathBuf> {
    None
}
