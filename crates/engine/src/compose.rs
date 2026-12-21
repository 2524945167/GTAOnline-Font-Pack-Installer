//! Offline composition from selected kits and an explicit original archive set.

mod install_mode;
mod targets;
pub use targets::{TargetArchive, additional_archives};

pub use install_mode::{
    ComposeTimings, ExternalArchive, InstallComposeOptions, InstallComposeOutput, JournalWriter,
    UPDATE_TOC_RESERVE, UPDATE_WASTE_LIMIT, Update2ReuseConfig, UpdateReuseConfig,
    compose_for_install,
};

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use rage::{
    cache::{self, Cache},
    crypto::NgKeys,
    rpf::{self, Archive, ChangeSet, Verification, WriteOptions},
};
use serde_json::{Value, json};
use time::{OffsetDateTime, macros::format_description};

use crate::{
    kit::{self, Kit, Locale},
    ops::{self, Registry},
    vfs::{ArchiveChanges, ArchiveInputs, Source, Vfs},
};

const MARKER: &str = "fontpack-installer.json";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Kit(#[from] kit::KitError),
    #[error(transparent)]
    Operation(#[from] ops::Error),
    #[error(transparent)]
    Archive(#[from] rpf::Error),
    #[error(transparent)]
    Cache(#[from] cache::Error),
    #[error(transparent)]
    Crypto(#[from] rage::crypto::Error),
    #[error("文件操作失败：{0}：{1}")]
    File(PathBuf, io::Error),
    #[error("JSON 格式无效：{0}")]
    Json(#[from] serde_json::Error),
    #[error("安装标记时间格式化失败：{0}")]
    Time(#[from] time::error::Format),
    #[error("输出目录位于只读输入内：{0}")]
    Output(PathBuf),
    #[error("归档 {archive} 回读失败：{problems:?}")]
    Verification {
        archive: String,
        problems: Vec<String>,
    },
    #[error("原版 rpf.cache 校验和不符")]
    Checksum,
}

pub struct Originals {
    pub update: PathBuf,
    pub update2: PathBuf,
    pub cache: PathBuf,
    pub common: Option<PathBuf>,
    pub additional: BTreeMap<String, PathBuf>,
    pub keys: Arc<NgKeys>,
    pub read_only: Vec<PathBuf>,
}

impl Originals {
    fn archive_inputs(&self) -> ArchiveInputs {
        let mut paths = self.additional.clone();
        if let Some(common) = &self.common {
            paths
                .entry("common.rpf".into())
                .or_insert_with(|| common.clone());
        }
        paths.insert("update.rpf".into(), self.update.clone());
        paths.insert("update2.rpf".into(), self.update2.clone());
        ArchiveInputs::new(paths, Arc::clone(&self.keys))
    }
}

pub struct Output {
    pub archives: BTreeMap<String, TargetArchive>,
    pub changed: BTreeMap<String, &'static str>,
    pub update: PathBuf,
    pub update2: PathBuf,
    pub cache: PathBuf,
    pub update2_generated: bool,
    pub verification: Vec<(String, Verification)>,
    pub sources: BTreeMap<String, Vec<Source>>,
    pub notes: Vec<String>,
}

pub fn compose(
    registry: Registry,
    kits: &[Kit],
    params: &BTreeMap<String, Value>,
    inputs: &Originals,
    destination: &Path,
) -> Result<Output, Error> {
    compose_with_operation(registry, kits, params, inputs, destination, None)
}

pub fn compose_with_operation(
    registry: Registry,
    kits: &[Kit],
    params: &BTreeMap<String, Value>,
    inputs: &Originals,
    destination: &Path,
    scheduled: Option<ops::Scheduled>,
) -> Result<Output, Error> {
    let originals = inputs.archive_inputs();
    let (marker, changes) = run_workspace(registry, kits, params, inputs, &originals, scheduled)?;
    let cache = read_cache(&inputs.cache)?;
    let output = create_output(destination, inputs, kits)?;
    write_output(output, marker, &originals, changes, inputs, cache)
}

pub(super) fn run_workspace(
    registry: Registry,
    kits: &[Kit],
    params: &BTreeMap<String, Value>,
    inputs: &Originals,
    originals: &ArchiveInputs,
    scheduled: Option<ops::Scheduled>,
) -> Result<(Vec<u8>, ArchiveChanges), Error> {
    let merged = kit::merge_and_validate(kits, Locale::ZhCn)?;
    let merge_notes = merged.notes.clone();
    let merged = merged.into_config()?;
    let mut workspace = Vfs::new([])
        .with_keys(Arc::clone(&inputs.keys))
        .with_archives(originals)
        .with_priorities(kits.iter().map(|kit| {
            let name = kit.resolve_name(Locale::ZhCn).to_owned();
            (kit.id.clone(), kit.priority, name)
        }))
        .with_notes(merge_notes);
    let font_sizes = kit::validate_selected_font_sizes(kits, params)?.unwrap_or((100, 100));
    let game_dir = inputs
        .common
        .as_deref()
        .and_then(Path::parent)
        .or_else(|| inputs.read_only.last().map(PathBuf::as_path));
    registry.execute(
        merged,
        kits,
        &mut workspace,
        font_sizes,
        game_dir,
        scheduled,
    )?;
    let marker = marker(kits, params)?;
    if workspace.needs_update_marker() {
        workspace.stage(
            &format!("update.rpf/{MARKER}"),
            marker.clone(),
            Source {
                operation: "marker",
                kits: Vec::new(),
            },
        )?;
    }
    Ok((marker, workspace.into_changes()?))
}

fn read_cache(path: &Path) -> Result<Cache, Error> {
    let bytes = at(path, fs::read(path))?;
    if !cache::verify_checksum(&bytes)? {
        return Err(Error::Checksum);
    }
    Ok(Cache::parse(&bytes)?)
}

fn write_output(
    output: PathBuf,
    marker: Vec<u8>,
    originals: &ArchiveInputs,
    changes: ArchiveChanges,
    inputs: &Originals,
    mut cache: Cache,
) -> Result<Output, Error> {
    let marker_path = output.join(MARKER);
    at(&marker_path, fs::write(&marker_path, marker))?;
    let update_dir = output.join("mods/update");
    at(&update_dir, fs::create_dir_all(&update_dir))?;
    let mut verification = Vec::new();
    let result = write_archive(
        "update.rpf",
        originals,
        &changes.archives,
        &update_dir,
        &inputs.keys,
        &mut cache,
        &mut verification,
    )?;
    let second = write_archive(
        "update2.rpf",
        originals,
        &changes.archives,
        &update_dir,
        &inputs.keys,
        &mut cache,
        &mut verification,
    )?;
    let archives = targets::write_additional(
        &output,
        originals,
        &inputs.keys,
        &changes.archives,
        &BTreeMap::new(),
        &mut cache,
        &mut verification,
    )?;
    let cache_path = output.join("rpf.cache");
    at(&cache_path, fs::write(&cache_path, cache.encode()?))?;
    Ok(Output {
        archives,
        changed: changes.changed,
        update: result.unwrap_or_else(|| inputs.update.clone()),
        update2_generated: second.is_some(),
        update2: second.unwrap_or_else(|| inputs.update2.clone()),
        cache: cache_path,
        verification,
        sources: changes.sources,
        notes: changes.notes,
    })
}

fn marker(kits: &[Kit], params: &BTreeMap<String, Value>) -> Result<Vec<u8>, Error> {
    let time = OffsetDateTime::now_utc().format(format_description!(
        "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
    ))?;
    let kits: Vec<_> = kits
        .iter()
        .map(|kit| json!({"id": kit.id, "version": kit.version}))
        .collect();
    Ok(serde_json::to_vec(
        &json!({"installer": kit::INSTALLER_COMPAT_VERSION, "time": time, "kits": kits, "params": params}),
    )?)
}

fn write_archive(
    name: &str,
    originals: &ArchiveInputs,
    changes: &BTreeMap<String, ChangeSet>,
    directory: &Path,
    keys: &Arc<NgKeys>,
    cache: &mut Cache,
    verification: &mut Vec<(String, Verification)>,
) -> Result<Option<PathBuf>, Error> {
    let Some(changes) = changes.get(name) else {
        return Ok(None);
    };
    let original = originals.open(name)?;
    let path = directory.join(name);
    let options = WriteOptions {
        toc_reserve: if name == "update.rpf" { 256 * 1024 } else { 0 },
    };
    original.rewrite(&path, changes, options)?;
    let reopened = Archive::open(&path, Arc::clone(keys))?;
    let report = rpf::verify(original, &reopened, changes)?;
    if !report.problems.is_empty() {
        return Err(Error::Verification {
            archive: name.into(),
            problems: report.problems,
        });
    }
    cache.replace_archive(&reopened)?;
    verification.push((name.into(), report));
    Ok(Some(path))
}

fn create_output(path: &Path, inputs: &Originals, kits: &[Kit]) -> Result<PathBuf, Error> {
    let absolute = at(path, std::path::absolute(path))?;
    let parent = absolute
        .parent()
        .ok_or_else(|| Error::Output(absolute.clone()))?;
    let name = absolute
        .file_name()
        .ok_or_else(|| Error::Output(absolute.clone()))?;
    let canonical = at(parent, parent.canonicalize())?.join(name);
    let archived = [&inputs.update, &inputs.update2, &inputs.cache]
        .into_iter()
        .chain(inputs.common.iter())
        .filter_map(|file| file.parent());
    for readonly in archived
        .chain(inputs.read_only.iter().map(PathBuf::as_path))
        .chain(
            kits.iter()
                .map(|kit| kit.dir.as_path())
                .filter(|dir| dir.is_dir()),
        )
    {
        let readonly = at(readonly, readonly.canonicalize())?;
        if canonical.starts_with(readonly) {
            return Err(Error::Output(canonical));
        }
    }
    at(&canonical, fs::create_dir(&canonical))?;
    Ok(canonical)
}

fn at<T>(path: &Path, result: io::Result<T>) -> Result<T, Error> {
    result.map_err(|error| Error::File(path.into(), error))
}
