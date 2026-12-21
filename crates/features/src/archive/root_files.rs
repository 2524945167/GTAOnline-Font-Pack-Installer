use std::path::PathBuf;

use engine::ops::{Ctx, Error, Op, Phase, Result};

use crate::support::Map;

pub struct RootFiles;

impl Op for RootFiles {
    const NAME: &'static str = "rootFiles";
    const SUMMARY: &'static str = "将文件部署到游戏根目录的相对路径";
    const EXAMPLE: &'static str = r#"{"mods/readme.txt":"kit:data/readme.txt"}"#;
    const KEYS: &'static [&'static str] = &["游戏目录下的相对路径"];
    const PHASE: Phase = Phase::RootFiles;
    type Config = Map<PathBuf>;

    fn apply(cfg: &Self::Config, _cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (target, source) in cfg {
            validate_root_rel_path(target)?;
            if !source.is_file() {
                return Err(Error::Invalid(format!(
                    "rootFiles 源文件不存在：{}",
                    source.display()
                )));
            }
        }
        Ok(())
    }
}

/// Validates and normalizes a game-root relative path (forward slashes, no traversal or drive prefix).
pub fn validate_root_rel_path(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(Error::Invalid(format!("非法根目录路径：{raw}")));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut parts = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') || seg.contains('\0') {
            return Err(Error::Invalid(format!("非法根目录路径：{raw}")));
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}
