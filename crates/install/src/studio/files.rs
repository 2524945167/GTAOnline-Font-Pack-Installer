use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use engine::kit::{self, IMPORTED_FILE, Locale, is_valid_kit_id};
use serde::Serialize;
use serde_json::{Value, json};

use super::Result;

pub struct Studio<'a> {
    home: &'a Path,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioEntry {
    pub id: String,
    pub name: String,
    pub updated_at: u64,
    pub path: PathBuf,
}

#[derive(Serialize)]
pub struct StudioFile {
    pub path: String,
    pub size: u64,
}

#[derive(Serialize)]
pub struct StudioKit {
    pub kit: Value,
    pub files: Vec<StudioFile>,
}

impl<'a> Studio<'a> {
    pub fn new(home: &'a Path) -> Self {
        Self { home }
    }

    fn root(&self) -> PathBuf {
        self.home.join("kits/custom")
    }

    fn path(&self, id: &str) -> Result<PathBuf> {
        if !is_valid_kit_id(id) {
            return Err(format!("组件 ID 无效：{id}").into());
        }
        Ok(self.root().join(id))
    }

    pub fn dir(&self, id: &str) -> Result<PathBuf> {
        let dir = self.path(id)?;
        if !dir.join("kit.json").is_file() {
            return Err(format!("工坊组件不存在：{id}").into());
        }
        Ok(dir)
    }

    pub fn list(&self, locale: Locale) -> Result<Vec<StudioEntry>> {
        let root = self.root();
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy().into_owned();
            let dir = entry.path();
            let file = dir.join("kit.json");
            if !entry.file_type()?.is_dir() || !is_valid_kit_id(&id) || !file.is_file() {
                continue;
            }
            let raw = read_kit(&dir)?;
            let name = raw
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    kit::parse_kit_json(raw, dir.clone(), None)
                        .ok()
                        .map(|kit| kit.resolve_name(locale).to_owned())
                })
                .unwrap_or_else(|| id.clone());
            let updated_at = engine::baseline::floor_unix_millis(file.metadata()?.modified()?);
            out.push(StudioEntry {
                id,
                name,
                updated_at,
                path: dir,
            });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    pub fn create(&self, id: &str, name: &str) -> Result<Value> {
        let dir = self.path(id)?;
        let kits = self.home.join("kits");
        if crate::is_restricted(id)
            || kits.is_dir() && crate::load_kits(&kits)?.iter().any(|kit| kit.id == id)
        {
            return Err(format!("组件已存在：{id}").into());
        }
        fs::create_dir_all(self.root())?;
        fs::create_dir(&dir)?;
        let raw = json!({"format": 1, "id": id, "name": name, "config": {}});
        let created = crate::write_json_durably(&dir.join("kit.json"), &raw, true).and_then(|()| {
            crate::write_bytes_durably(
                &dir.join(IMPORTED_FILE),
                engine::baseline::floor_unix_millis(SystemTime::now())
                    .to_string()
                    .as_bytes(),
            )
        });
        if let Err(err) = created {
            let _ = fs::remove_dir_all(&dir);
            return Err(err.into());
        }
        Ok(raw)
    }

    pub fn get(&self, id: &str) -> Result<StudioKit> {
        let dir = self.dir(id)?;
        let kit = read_kit(&dir)?;
        let files = if dir.join("data").is_dir() {
            walk_files(&dir.join("data"))?
                .into_iter()
                .map(|path| {
                    let path = format!("data/{path}");
                    let size = dir.join(&path).metadata()?.len();
                    Ok(StudioFile { path, size })
                })
                .collect::<io::Result<_>>()?
        } else {
            Vec::new()
        };
        Ok(StudioKit { kit, files })
    }

    pub fn save(&self, id: &str, raw: &Value, locale: Locale) -> Result<Vec<String>> {
        let dir = self.dir(id)?;
        let mut problems = Vec::new();
        match kit::parse_kit_json(raw.clone(), dir.clone(), None) {
            Err(err) => problems.push(err.to_string()),
            Ok(parsed) => {
                let mut catalog = crate::load_kits(&self.home.join("kits"))?;
                catalog.retain(|kit| kit.dir != dir);
                catalog.push(parsed.clone());
                if let Err(err) = kit::validate_registry(&catalog) {
                    problems.push(err.to_string());
                }
                if parsed.id != id {
                    problems.push(format!("组件 ID 必须与目录名一致：{id}"));
                }
                if let Some(problem) = &parsed.problem {
                    problems.push(problem.clone());
                }
                if let Some(placement) = &parsed.placement {
                    let features = fs::read_to_string(self.home.join("features.json"))
                        .ok()
                        .and_then(|raw| {
                            serde_json::from_str::<kit::Features>(
                                raw.trim_start_matches('\u{feff}'),
                            )
                            .ok()
                        });
                    problems.extend(placement.problem(features.as_ref()));
                }
                match features::prepare_kits(&[parsed], &Default::default(), locale) {
                    Ok(kits) => {
                        problems.extend(features::full_registry().config_problems(&kits[0].config))
                    }
                    Err(err) => problems.push(err.to_string()),
                }
            }
        }
        crate::write_json_durably(&dir.join("kit.json"), raw, true)?;
        Ok(problems)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        Ok(fs::remove_dir_all(self.dir(id)?)?)
    }

    pub fn add_files(&self, id: &str, dir: Option<&str>, files: &[PathBuf]) -> Result<Vec<String>> {
        let dir = dir.filter(|dir| !dir.is_empty());
        files
            .iter()
            .map(|source| {
                let name = source
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or("无效文件名")?;
                let relative = dir.map_or_else(|| name.to_owned(), |dir| format!("{dir}/{name}"));
                self.add_data(id, &relative, &mut fs::File::open(source)?)
            })
            .collect()
    }

    pub fn add_data(&self, id: &str, relative: &str, data: &mut impl io::Read) -> Result<String> {
        let dir = self.dir(id)?;
        let relative = format!("data/{}", relative.replace('\\', "/"));
        let target = data_path(&dir, &relative)?;
        let parent = target.parent().ok_or("文件路径没有父目录")?;
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        io::copy(data, temp.as_file_mut())?;
        temp.flush()?;
        temp.persist(target)?;
        Ok(relative)
    }

    pub fn remove_file(&self, id: &str, path: &str) -> Result<()> {
        Ok(fs::remove_file(data_path(&self.dir(id)?, path)?)?)
    }
}

fn data_path(dir: &Path, relative: &str) -> Result<PathBuf> {
    let normalized = relative.replace('\\', "/");
    if !normalized.starts_with("data/") {
        return Err("只能操作 data/ 下的文件".into());
    }
    let target = crate::transaction::root::join_safe_rel(dir, &normalized)?;
    let canonical = dir.canonicalize()?;
    for ancestor in target.ancestors().take_while(|path| *path != dir) {
        if let Ok(actual) = ancestor.canonicalize()
            && !actual.starts_with(&canonical)
        {
            return Err(format!("文件路径跳出了组件目录：{relative}").into());
        }
    }
    Ok(target)
}

fn read_kit(dir: &Path) -> Result<Value> {
    Ok(serde_json::from_str(
        fs::read_to_string(dir.join("kit.json"))?.trim_start_matches('\u{feff}'),
    )?)
}

pub(super) fn walk_files(root: &Path) -> io::Result<Vec<String>> {
    fn visit(dir: &Path, prefix: &str, out: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = format!(
                "{prefix}{}",
                entry
                    .file_name()
                    .into_string()
                    .map_err(|_| io::Error::other("文件名无法转换为 Unicode"))?
            );
            let kind = entry.file_type()?;
            if kind.is_dir() {
                visit(&entry.path(), &format!("{name}/"), out)?;
            } else if kind.is_file() {
                out.push(name);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    visit(root, "", &mut out)?;
    out.sort_unstable();
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn drafts_keep_their_source_and_data_inside_the_kit() {
        let temp = tempfile::tempdir().unwrap();
        let studio = Studio::new(temp.path());
        let mut raw = studio.create("sample", "示例").unwrap();
        assert!(studio.dir("sample").unwrap().join(IMPORTED_FILE).is_file());
        assert!(
            studio
                .add_data("sample", "../escape.txt", &mut &b"no"[..])
                .is_err()
        );
        assert_eq!(
            studio
                .add_data("sample", "a/test.txt", &mut &b"yes"[..])
                .unwrap(),
            "data/a/test.txt"
        );
        assert_eq!(studio.get("sample").unwrap().files[0].size, 3);
        assert!(studio.remove_file("sample", "kit.json").is_err());
        raw["config"]["xmlScale"] = json!(12);
        assert!(
            !studio
                .save("sample", &raw, Locale::ZhCn)
                .unwrap()
                .is_empty()
        );
        assert_eq!(studio.get("sample").unwrap().kit, raw);
        raw["config"] = Value::Null;
        assert!(
            !studio
                .save("sample", &raw, Locale::ZhCn)
                .unwrap()
                .is_empty()
        );
        assert!(
            crate::load_kits(&temp.path().join("kits"))
                .unwrap()
                .is_empty()
        );
    }
}
