use std::path::PathBuf;

use engine::{
    kit::Kit,
    ops::{Ctx, Error, Op, Phase, Result, tree_files},
};
use serde::Deserialize;

use super::root_files::validate_root_rel_path;

pub struct RootTrees;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct RootTree {
    /// 要复制到游戏目录的源目录。
    pub from: PathBuf,
    #[serde(default)]
    /// 更新组件时应保留的相对文件路径。
    pub keep: Vec<String>,
}

/// A loose file deployed into the game root directory (`Zl` entry in Node).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootFileEntry {
    pub to: String,
    pub from: PathBuf,
    pub keep: bool,
}

impl Op for RootTrees {
    const NAME: &'static str = "rootTrees";
    const SUMMARY: &'static str = "将目录树部署到游戏根目录";
    const EXAMPLE: &'static str = r#"[{"from":"kit:data/game-root"}]"#;
    const PHASE: Phase = Phase::RootTrees;
    type Config = Vec<RootTree>;

    fn apply(cfg: &Self::Config, _cx: &mut Ctx<'_, '_>) -> Result<()> {
        for tree in cfg {
            for (rel, _) in tree_files(&tree.from, &[])? {
                validate_root_rel_path(&rel)?;
            }
            for keep in &tree.keep {
                validate_root_rel_path(keep)?;
            }
        }
        Ok(())
    }
}

/// Collects all loose game-root files declared by `rootFiles` and `rootTrees` across selected kits.
pub fn collect_root_entries(kits: &[Kit]) -> Result<Vec<RootFileEntry>> {
    let mut entries = Vec::new();
    for kit in kits {
        if let Some(value) = kit.config.get("rootFiles") {
            let map: std::collections::BTreeMap<String, PathBuf> =
                serde_json::from_value(value.clone()).map_err(|source| Error::Config {
                    name: "rootFiles".into(),
                    source,
                })?;
            for (to, from) in map {
                entries.push(RootFileEntry {
                    to: validate_root_rel_path(&to)?,
                    from,
                    keep: false,
                });
            }
        }
        if let Some(value) = kit.config.get("rootTrees") {
            let trees: Vec<RootTree> =
                serde_json::from_value(value.clone()).map_err(|source| Error::Config {
                    name: "rootTrees".into(),
                    source,
                })?;
            for tree in trees {
                for (rel, file) in tree_files(&tree.from, &[])? {
                    let to = validate_root_rel_path(&rel)?;
                    let keep = tree.keep.iter().any(|k| k == &to);
                    entries.push(RootFileEntry {
                        to,
                        from: file,
                        keep,
                    });
                }
            }
        }
    }
    Ok(entries)
}
