use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::rpf::{Archive, ChangeSet, Encryption, EntryKind, NewEntry, Storage, WriteOptions};
use serde::Deserialize;

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

pub struct RpfReplace;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct RpfReplaceSpec {
    /// 要替换的嵌套归档游戏路径。
    path: String,
    /// 提供替换内容的组件 RPF 文件。加密的 RPF 改名后打不开，文件名要和 path 最后一段一致。
    from: PathBuf,
    #[serde(default)]
    /// 要从源归档中取出的内部路径。
    inner: Option<String>,
    #[serde(default, rename = "keepVanilla")]
    /// 为真时保留原版中未被源归档覆盖的条目。
    keep_vanilla: bool,
}

impl Op for RpfReplace {
    const NAME: &'static str = "rpfReplace";
    const SUMMARY: &'static str = "用组件材料重建并替换嵌套归档";
    const EXAMPLE: &'static str = r#"[{"path":"update.rpf/x64/patch/data/cdimages/scaleform_minimap.rpf","from":"kit:data/scaleform_minimap.rpf"}]"#;
    const PHASE: Phase = Phase::RpfReplace;
    type Config = Vec<RpfReplaceSpec>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cfg.is_empty() {
            return Ok(());
        }
        let keys = cx.keys()?;
        for spec in cfg {
            let vanilla_children = cx.original_direct_children(&spec.path)?;
            if vanilla_children.is_empty() {
                return Err(Error::Invalid(format!(
                    "rpfReplace：{} 不在原版归档中",
                    spec.path
                )));
            }
            let target_name = spec
                .path
                .rsplit(['/', '\\'])
                .next()
                .ok_or_else(|| Error::Invalid(format!("rpfReplace：路径无效 {}", spec.path)))?;
            let bytes = build_replacement_archive(spec, target_name, &vanilla_children, &keys, cx)?;
            cx.stage(&spec.path, bytes)?;
        }
        Ok(())
    }
}

fn build_replacement_archive(
    spec: &RpfReplaceSpec,
    target_name: &str,
    vanilla_children: &[(String, EntryKind, Vec<u8>)],
    keys: &Arc<rage::crypto::NgKeys>,
    cx: &Ctx<'_, '_>,
) -> Result<Vec<u8>> {
    let raw_bytes = if let Some(inner) = &spec.inner {
        let donor = Archive::open(&spec.from, Arc::clone(keys))?;
        let found = donor.find(inner).ok_or_else(|| {
            Error::Invalid(format!(
                "rpfReplace：在 {} 中找不到子归档 {inner}",
                spec.from.display()
            ))
        })?;
        found.read_stored()?
    } else {
        cx.kit_file(&spec.from)?
    };

    let archive = Archive::from_bytes(
        Arc::from(raw_bytes.as_slice()),
        target_name,
        Arc::clone(keys),
    )
    .map_err(|err| {
        Error::Invalid(format!(
            "rpfReplace：{} 无法按目标名 {target_name} 读取为有效归档：{err}",
            spec.from.display()
        ))
    })?;

    if !spec.keep_vanilla && archive.archives().all(|n| n.encryption() == Encryption::Ng) {
        return Ok(raw_bytes);
    }

    let mut changes = ChangeSet::default();
    if spec.keep_vanilla {
        merge_vanilla_children(&archive, vanilla_children, &mut changes)?;
    }

    let tmp_path = std::env::temp_dir().join(format!(
        "rust-rpfreplace-{}-{}.rpf",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_file(&tmp_path);
    if let Err(err) = archive.rewrite(&tmp_path, &changes, WriteOptions::default()) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    let out = fs::read(&tmp_path).map_err(|source| Error::File {
        path: tmp_path.display().to_string(),
        source,
    });
    let _ = fs::remove_file(&tmp_path);
    out
}

fn merge_vanilla_children(
    archive: &Archive,
    vanilla_children: &[(String, EntryKind, Vec<u8>)],
    changes: &mut ChangeSet,
) -> Result<()> {
    let donor_names: BTreeSet<String> = archive
        .entries()
        .filter(|e| !e.entry().path().contains('/'))
        .map(|e| e.entry().name().to_ascii_lowercase())
        .collect();
    for (name, kind, data) in vanilla_children {
        if donor_names.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        let new_entry = match *kind {
            EntryKind::Resource {
                system, graphics, ..
            } => NewEntry::Resource {
                bytes: data.clone(),
                system,
                graphics,
            },
            EntryKind::Binary {
                packed, encrypted, ..
            } => NewEntry::Binary {
                bytes: data.clone(),
                storage: Storage {
                    compressed: packed != 0,
                    encrypted,
                },
            },
            EntryKind::Directory { .. } => continue,
        };
        changes.put(name, new_entry)?;
    }
    Ok(())
}
