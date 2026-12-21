use std::{
    fs::{self, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::UNIX_EPOCH,
};

use fontkit::{CoverageRow, FontFace, MAX_FONT_BYTES, MIN_FONT_BYTES, PLATFORMS};
use serde::{Deserialize, Serialize};

use super::{
    Error, Result, at, invalid,
    recipe::{Recipe, font_hash},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontRecord {
    pub font_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub font_type: String,
    pub fs_type: u16,
    pub glyphs: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bmp_glyphs: Option<usize>,
    pub coverage: Vec<CoverageRow>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetadataFile {
    #[serde(flatten)]
    record: FontRecord,
    schema_version: u8,
    source_size: u64,
    source_mtime_ms: f64,
}

pub fn import(backup: &Path, path: &Path) -> Result<FontRecord> {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("ttf") || s.eq_ignore_ascii_case("otf"))
    {
        return Err(invalid("请选择 .ttf 或 .otf 字体文件"));
    }
    let data = read_font(path)?;
    let fallback = path.file_name().and_then(|name| name.to_str());
    let face = FontFace::from_bytes(data.clone(), fallback)?;
    let record = record(&face);
    let root = backup.join("font-imports");
    let folder = root.join(font_hash(&record.font_id)?);
    for dir in [backup, root.as_path(), folder.as_path()] {
        if plain(dir, true)?.is_none() {
            at(dir, fs::create_dir_all(dir))?;
        }
        required(dir, true)?;
    }
    let dest = folder.join(format!("source.{}", record.font_type));
    store_source(&dest, &data, &record.font_id)?;
    let stat = required(&dest, false)?;
    let metadata = MetadataFile {
        record: record.clone(),
        schema_version: 1,
        source_size: stat.len(),
        source_mtime_ms: modified_ms(&dest, &stat)?,
    };
    let mut json = serde_json::to_vec(&metadata)?;
    json.push(b'\n');
    let staging = Staging::write(&folder, &json)?;
    let target = folder.join("metadata.json");
    plain(&target, false)?;
    at(&target, fs::rename(&staging.0, &target))?;
    Ok(record)
}

fn record(face: &FontFace) -> FontRecord {
    let info = face.metadata();
    let font_type = match info.font_type {
        fontkit::FontType::Ttf => "ttf",
        fontkit::FontType::Otf => "otf",
    };
    FontRecord {
        font_id: info.font_id.clone(),
        name: info.name.clone(),
        font_type: font_type.into(),
        fs_type: info.fs_type,
        glyphs: info.glyphs,
        bmp_glyphs: Some(info.bmp_glyphs),
        coverage: face.coverage(),
    }
}

fn store_source(path: &Path, bytes: &[u8], id: &str) -> Result<()> {
    if plain(path, false)?.is_none() {
        let dir = path.parent().ok_or_else(|| invalid("字体保存路径无效"))?;
        let staging = Staging::write(dir, bytes)?;
        match fs::hard_link(&staging.0, path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return at(path, Err(error)),
        }
    }
    required(path, false)?;
    if super::digest(read_font(path)?) != font_hash(id)? {
        return Err(invalid(format!("导入字体哈希不符：{id}")));
    }
    Ok(())
}

struct Staging(PathBuf);

impl Staging {
    fn write(dir: &Path, bytes: &[u8]) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let file = dir.join(format!(
                "font-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match OpenOptions::new().write(true).create_new(true).open(&file) {
                Ok(mut stream) => {
                    let staged = Self(file);
                    at(&staged.0, stream.write_all(bytes))?;
                    return Ok(staged);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return at(&file, Err(error)),
            }
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn list_imports(backup: &Path) -> Vec<FontRecord> {
    let root = backup.join("font-imports");
    if !matches!(plain(backup, true), Ok(Some(_))) || !matches!(plain(&root, true), Ok(Some(_))) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut records: Vec<_> = entries
        .flatten()
        .filter_map(|entry| read_record(&entry.path()).ok())
        .collect();
    records.sort_by(|a, b| a.font_id.cmp(&b.font_id));
    records
}

fn read_record(dir: &Path) -> Result<FontRecord> {
    required(dir, true)?;
    let id = format!(
        "sha256:{}",
        dir.file_name().and_then(|n| n.to_str()).unwrap_or("")
    );
    font_hash(&id)?;
    let path = dir.join("metadata.json");
    if required(&path, false)?.len() > 65_536 {
        return Err(invalid("元数据文件过大"));
    }
    let metadata: MetadataFile = serde_json::from_slice(&at(&path, fs::read(&path))?)?;
    let mut record = metadata.record;
    if metadata.schema_version != 1
        || id != record.font_id
        || record.name.trim().is_empty()
        || !matches!(record.font_type.as_str(), "ttf" | "otf")
        || record.glyphs == 0
        || record.coverage.len() != PLATFORMS.len()
        || !record.coverage.iter().zip(PLATFORMS).all(|(row, lang)| {
            row.lang == *lang
                && row
                    .missing
                    .iter()
                    .all(|ch| ch.chars().count() == 1 && row.sample.contains(ch))
        })
    {
        return Err(invalid("元数据格式无效"));
    }
    let source = dir.join(format!("source.{}", record.font_type));
    let stat = required(&source, false)?;
    if stat.len() != metadata.source_size
        || !mtime_matches(modified_ms(&source, &stat)?, metadata.source_mtime_ms)
        || !(MIN_FONT_BYTES as u64..=MAX_FONT_BYTES as u64).contains(&stat.len())
    {
        return Err(invalid("原始字体已更改"));
    }
    record.bmp_glyphs = None;
    Ok(record)
}

pub(super) fn load_import(path: &Path, id: &str) -> Result<Arc<FontFace>> {
    let data = read_font(path)?;
    let face = FontFace::from_bytes(data, path.file_name().and_then(|n| n.to_str()))?;
    if face.metadata().font_id != id {
        return Err(invalid(format!("导入字体哈希不符：{id}")));
    }
    Ok(Arc::new(face))
}

pub(super) fn import_identity(
    backup: &Path,
    id: &str,
) -> Result<(PathBuf, engine::baseline::FileIdentity)> {
    let root = backup.join("font-imports");
    let dir = root.join(font_hash(id)?);
    for folder in [backup, root.as_path(), dir.as_path()] {
        required(folder, true)?;
    }
    for name in ["source.ttf", "source.otf"] {
        let path = dir.join(name);
        if plain(&path, false)?.is_some()
            && let Some(stamp) = engine::baseline::FileIdentity::from_path(&path)?
        {
            return Ok((path, stamp));
        }
    }
    Err(invalid(format!("找不到导入字体：{id}")))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub font_id: String,
    pub removed: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveRequest {
    pub font_id: String,
}

pub fn remove(
    backup: &Path,
    request: &RemoveRequest,
    installed: Option<&Recipe>,
) -> Result<Removed> {
    let font_id = request.font_id.as_str();
    let hash = font_hash(font_id)?;
    if installed.is_some_and(|r| {
        r.positions
            .values()
            .any(|c| c.source == super::Source::Import && c.font_id.as_deref() == Some(font_id))
    }) {
        return Err(Error::FontInUse);
    }
    let root = backup.join("font-imports");
    let dir = root.join(hash);
    for path in [backup, root.as_path(), dir.as_path()] {
        if plain(path, true)?.is_none() {
            return Ok(Removed {
                font_id: font_id.into(),
                removed: false,
            });
        }
    }
    let parent = at(backup, backup.canonicalize())?;
    let actual = at(&dir, dir.canonicalize())?;
    if actual != parent.join("font-imports").join(hash) {
        return Err(invalid("导入字体目录超出允许范围"));
    }
    check_tree(&actual)?;
    at(&actual, fs::remove_dir_all(&actual))?;
    Ok(Removed {
        font_id: font_id.into(),
        removed: true,
    })
}

fn check_tree(path: &Path) -> Result<()> {
    for entry in at(path, fs::read_dir(path))? {
        let child = at(path, entry)?.path();
        let meta = at(&child, fs::symlink_metadata(&child))?;
        if reparse(&meta) {
            return Err(invalid("导入字体目录包含重解析点"));
        }
        if meta.is_dir() {
            check_tree(&child)?;
        }
    }
    Ok(())
}

fn read_font(path: &Path) -> Result<Vec<u8>> {
    let file = at(path, fs::File::open(path))?;
    let info = at(path, file.metadata())?;
    if !info.is_file() || !(MIN_FONT_BYTES as u64..=MAX_FONT_BYTES as u64).contains(&info.len()) {
        return Err(invalid("字体文件大小无效"));
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    at(path, file.take(info.len() + 1).read_to_end(&mut bytes))?;
    if bytes.len() as u64 != info.len() {
        return Err(invalid("读取期间字体已更改"));
    }
    Ok(bytes)
}

fn mtime_matches(actual: f64, recorded: f64) -> bool {
    if actual == recorded {
        return true;
    }
    // `serde_json` can round 17-digit millisecond timestamps by 1 ULP on parse.
    serde_json::to_string(&actual)
        .ok()
        .and_then(|text| serde_json::from_str::<f64>(&text).ok())
        == Some(recorded)
}

fn modified_ms(path: &Path, stat: &Metadata) -> Result<f64> {
    let time = at(path, stat.modified())?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid("字体时间戳无效"))?;
    Ok(time.as_secs() as f64 * 1000.0 + f64::from(time.subsec_nanos()) / 1_000_000.0)
}

fn required(path: &Path, directory: bool) -> Result<Metadata> {
    plain(path, directory)?.ok_or_else(|| invalid(format!("文件不存在：{}", path.display())))
}

fn plain(path: &Path, directory: bool) -> Result<Option<Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return at(path, Err(error)),
    };
    if reparse(&meta)
        || !(if directory {
            meta.is_dir()
        } else {
            meta.is_file()
        })
    {
        return Err(invalid(format!(
            "不是普通文件或目录，或包含重解析点：{}",
            path.display()
        )));
    }
    Ok(Some(meta))
}

fn reparse(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}
