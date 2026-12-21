use std::collections::BTreeMap;

use std::{path::PathBuf, sync::Arc};

use rage::{
    crypto::NgKeys,
    rpf::{Archive, EntryProvenance, OverlayReport},
};

use super::Error;
use crate::vfs::{ArchiveChanges, ArchiveInputs};

pub struct ExternalArchive {
    pub path: PathBuf,
    pub stamp: String,
    pub previous: EntryProvenance,
    pub stamp_matches: bool,
    pub legacy: bool,
}

pub(super) fn apply(
    originals: &ArchiveInputs,
    changes: &mut ArchiveChanges,
    external: &[Option<ExternalArchive>; 2],
    keys: &Arc<NgKeys>,
) -> Result<[OverlayReport; 2], Error> {
    let mut reports = [OverlayReport::default(), OverlayReport::default()];
    for ((name, external), report) in ["update.rpf", "update2.rpf"]
        .into_iter()
        .zip(external)
        .zip(&mut reports)
    {
        let Some(external) = external else { continue };
        if external.stamp_matches && external.previous.preserved.is_empty() {
            continue;
        }
        let base = originals.open(name)?;
        let current = Archive::open_named(&external.path, name, Arc::clone(keys))?;
        let mut set = changes.archives.remove(name).unwrap_or_default();
        *report =
            set.preserve_external(base, &current, &external.previous, external.stamp_matches)?;
        if !set.is_empty() {
            changes.archives.insert(name.into(), set);
        }
    }
    Ok(reports)
}

pub(super) fn stamps(external: &[Option<ExternalArchive>; 2]) -> [Option<String>; 2] {
    external
        .each_ref()
        .map(|info| info.as_ref().map(|info| info.stamp.clone()))
}

pub(super) fn can_append(external: Option<&ExternalArchive>, overlay: &OverlayReport) -> bool {
    external.is_none_or(|info| info.stamp_matches) && overlay.preserved.is_empty()
}

pub(super) fn warnings(
    [update, update2]: [&OverlayReport; 2],
    external: &[Option<ExternalArchive>; 2],
) -> Vec<String> {
    let counts = [update.preserved.len(), update2.preserved.len()];
    let total = counts.iter().sum::<usize>();
    let mut warnings = Vec::new();
    if total > 0 {
        warnings.push(format!(
            "[警告] 保留了其他工具的 {total} 项改动（update.rpf {} 项、update2.rpf {} 项）。",
            counts[0], counts[1]
        ));
    }
    let descriptions = [
        (
            "与本次组件冲突，已采用组件内容",
            &update.conflicts,
            &update2.conflicts,
        ),
        (
            "检测到外部删除，已保留备份中的条目",
            &update.deleted,
            &update2.deleted,
        ),
        (
            "外部条目与备份归档结构不兼容，未保留",
            &update.unsupported,
            &update2.unsupported,
        ),
    ];
    for (description, first, second) in descriptions {
        let count = first.len() + second.len();
        if count > 0 {
            let paths = first
                .iter()
                .map(|p| format!("update.rpf/{p}"))
                .chain(second.iter().map(|p| format!("update2.rpf/{p}")))
                .take(20)
                .collect::<Vec<_>>();
            warnings.push(format!(
                "[警告] {description}（共 {count} 项）：{}。",
                paths.join("、")
            ));
        }
    }
    if external
        .iter()
        .flatten()
        .any(|archive| archive.legacy && !archive.stamp_matches)
    {
        warnings.push("[警告] 旧版安装缺少条目记录，无法区分旧组件和外部改动，未与本次组件冲突的差异已按外部改动处理。".into());
    }
    warnings
}

pub(super) fn apply_additional(
    originals: &ArchiveInputs,
    keys: &Arc<NgKeys>,
    changes: &mut ArchiveChanges,
    external: &BTreeMap<String, ExternalArchive>,
    warnings: &mut Vec<String>,
) -> Result<BTreeMap<String, OverlayReport>, Error> {
    let mut overlays = BTreeMap::new();
    for (name, current) in external {
        if current.stamp_matches && current.previous.preserved.is_empty() {
            continue;
        }
        let base = originals.open(name)?;
        let live = Archive::open(&current.path, Arc::clone(keys))?;
        let mut set = changes.archives.remove(name).unwrap_or_default();
        let overlay =
            set.preserve_external(base, &live, &current.previous, current.stamp_matches)?;
        for (count, action) in [
            (overlay.preserved.len(), "保留外部改动"),
            (overlay.conflicts.len(), "冲突时采用组件内容"),
            (overlay.deleted.len(), "外部删除已恢复"),
            (overlay.unsupported.len(), "跳过不兼容的外部条目"),
        ] {
            if count > 0 {
                warnings.push(format!("[警告] {name}：{action} {count} 项"));
            }
        }
        if !set.is_empty() {
            changes.archives.insert(name.clone(), set);
            overlays.insert(name.clone(), overlay);
        }
    }
    Ok(overlays)
}
