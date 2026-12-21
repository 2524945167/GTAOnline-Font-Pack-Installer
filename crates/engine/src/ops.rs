//! Operation schema and typed dispatch shared by the kit loader and composer.

mod filesystem;
mod phase;
mod query;
mod schedule;
mod schema;

use std::{collections::BTreeMap, fs, path::Path};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::{
    kit::Kit,
    vfs::{Source, Vfs},
};

pub use filesystem::tree_files;
pub use phase::Phase;
pub use schedule::Scheduled;
use schema::name_eq;
pub use schema::{ALLOWED_OPS, CatalogEntry};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Rpf(#[from] rage::rpf::Error),
    #[error("未知操作：{0}")]
    Unknown(String),
    #[error("操作已识别，尚未实现：{0}")]
    Unsupported(String),
    #[error("操作 {name} 的配置无效：{source}")]
    Config {
        name: String,
        source: serde_json::Error,
    },
    #[error("找不到工作区条目：{0}")]
    Missing(String),
    #[error("条目写入冲突：{path}，{before:?} 与 {after:?}")]
    Conflict {
        path: String,
        before: Vec<Source>,
        after: Source,
    },
    #[error("读取 {path} 失败：{source}")]
    File {
        path: String,
        source: std::io::Error,
    },
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Text(#[from] rage::text::Error),
    #[error(transparent)]
    Gfx(#[from] rage::gfx::Error),
    #[error(transparent)]
    Avm1(#[from] rage::avm1::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

pub trait Op {
    const NAME: &'static str;
    const PHASE: Phase;
    const SUMMARY: &'static str = "";
    const EXAMPLE: &'static str = "";
    /// What the author-chosen keys of `Config` mean, outermost level first.
    const KEYS: &'static [&'static str] = &[];
    type Config: DeserializeOwned + 'static;
    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()>;
}

type Action = Box<dyn FnOnce(&mut Ctx<'_, '_>) -> Result<()>>;
type Prepare = fn(Value) -> Result<Action>;

pub struct Handler {
    name: &'static str,
    phase: Phase,
    prepare: Prepare,
    summary: &'static str,
    schema: fn() -> schemars::Schema,
}

#[macro_export]
macro_rules! register_ops {
    ($($op:ty),* $(,)?) => { $crate::ops::Registry::new(&[$($crate::ops::Handler::of::<$op>()),*]) };
}

#[derive(Clone, Copy)]
pub struct Registry(&'static [Handler], &'static [Handler]);

impl Registry {
    pub const fn new(handlers: &'static [Handler]) -> Self {
        let mut i = 0;
        while i < handlers.len() {
            let name = handlers[i].name;
            let mut key = 0;
            while key < ALLOWED_OPS.len() && !name_eq(name, ALLOWED_OPS[key]) {
                key += 1;
            }
            assert!(key != ALLOWED_OPS.len(), "operation outside the kit schema");
            let mut previous = 0;
            while previous < i {
                assert!(
                    !name_eq(name, handlers[previous].name),
                    "duplicate operation"
                );
                previous += 1;
            }
            i += 1;
        }
        Self(handlers, &[])
    }

    pub fn with(self, other: Self) -> Self {
        assert!(self.1.is_empty() && other.1.is_empty());
        assert!(other.0.iter().all(|handler| {
            self.0
                .iter()
                .all(|primary| primary.name != handler.name || primary.phase < handler.phase)
        }));
        Self(self.0, other.0)
    }

    fn handlers(self) -> impl Iterator<Item = &'static Handler> {
        self.0.iter().chain(self.1)
    }

    pub fn supports(self, name: &str) -> bool {
        self.handlers().any(|handler| handler.name == name)
    }

    pub(crate) fn execute(
        self,
        config: Map<String, Value>,
        kits: &[Kit],
        vfs: &mut Vfs<'_>,
        font_sizes: (u32, u32),
        game_dir: Option<&Path>,
        scheduled: Option<Scheduled>,
    ) -> Result<()> {
        let mut steps = BTreeMap::<Phase, Vec<(Source, Action)>>::new();
        if let Some(extra) = scheduled {
            steps
                .entry(extra.phase)
                .or_default()
                .push((extra.source, extra.action));
        }
        for (name, cfg) in &config {
            if !ALLOWED_OPS.contains(&name.as_str()) {
                return Err(Error::Unknown(name.clone()));
            }
            let mut handlers = self.handlers().filter(|op| op.name == name).peekable();
            if handlers.peek().is_none() {
                return Err(Error::Unsupported(name.clone()));
            }
            let contributors = kits
                .iter()
                .filter(|kit| kit.config.contains_key(name))
                .map(|kit| kit.id.clone())
                .collect::<Vec<_>>();
            for handler in handlers {
                let source = Source {
                    operation: handler.name,
                    kits: contributors.clone(),
                };
                steps
                    .entry(handler.phase)
                    .or_default()
                    .push((source, (handler.prepare)(cfg.clone())?));
            }
        }
        while let Some((phase, actions)) = steps.pop_first() {
            for (source, action) in actions {
                let mut cx = Ctx {
                    vfs,
                    source,
                    steps: &mut steps,
                    phase,
                    kits,
                    config: &config,
                    font_sizes,
                    game_dir,
                };
                action(&mut cx)?;
            }
        }
        Ok(())
    }
}

pub struct Ctx<'a, 'b> {
    vfs: &'a mut Vfs<'b>,
    source: Source,
    steps: &'a mut BTreeMap<Phase, Vec<(Source, Action)>>,
    phase: Phase,
    kits: &'a [Kit],
    config: &'a Map<String, Value>,
    font_sizes: (u32, u32),
    game_dir: Option<&'a Path>,
}

impl Ctx<'_, '_> {
    pub fn config(&self, name: &str) -> Option<&Value> {
        self.config.get(name)
    }
    pub fn font_sizes(&self) -> (u32, u32) {
        self.font_sizes
    }
    pub fn game_dir(&self) -> Option<&Path> {
        self.game_dir
    }
    pub fn is_changed(&self, path: &str) -> Result<bool> {
        self.vfs.is_changed(path)
    }
    pub fn binary_template(&self, folder: &str, extension: &str) -> Result<rage::rpf::Storage> {
        self.vfs.binary_template(folder, extension)
    }
    pub fn stage_binary(
        &mut self,
        path: &str,
        bytes: Vec<u8>,
        storage: rage::rpf::Storage,
    ) -> Result<()> {
        self.vfs
            .stage_binary(path, bytes, storage, self.source.clone())
    }
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        self.vfs.read(path)
    }
    pub fn original(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.vfs.read_original(path)
    }
    pub fn has_original(&self, path: &str) -> Result<bool> {
        self.vfs.exists_in_original(path)
    }
    pub fn read_original_resource(&self, path: &str) -> Result<(Vec<u8>, u32, u32)> {
        self.vfs.read_original_resource(path)
    }
    pub fn is_staged(&self, path: &str) -> Result<bool> {
        self.vfs.is_staged(path)
    }
    pub fn list_paths(&self, root: &str, prefix: &str) -> Vec<String> {
        self.vfs.list_paths(root, prefix)
    }
    pub fn staged_paths(&self, prefix: &str) -> Vec<String> {
        self.vfs.staged_paths(prefix)
    }
    pub fn original_direct_children(
        &self,
        path: &str,
    ) -> Result<Vec<(String, rage::rpf::EntryKind, Vec<u8>)>> {
        self.vfs.original_direct_children(path)
    }
    pub fn keys(&self) -> Result<std::sync::Arc<rage::crypto::NgKeys>> {
        self.vfs
            .keys()
            .ok_or_else(|| Error::Invalid("当前工作区未提供 NG 密钥".into()))
    }
    pub fn kits(&self) -> &[Kit] {
        self.kits
    }
    pub fn edit(&mut self, path: &str, bytes: Vec<u8>) -> Result<()> {
        self.vfs.amend(path, bytes, self.target_source(path, None))
    }
    pub fn stage(&mut self, path: &str, bytes: Vec<u8>) -> Result<()> {
        self.vfs.stage(path, bytes, self.target_source(path, None))
    }
    pub fn stage_last(&mut self, path: &str, bytes: Vec<u8>) -> Result<()> {
        self.vfs
            .stage_last(path, bytes, self.target_source(path, None))
    }
    pub fn replace(&mut self, path: &str, bytes: Vec<u8>) -> Result<()> {
        self.vfs.replace(path, bytes, self.source.clone())
    }
    pub fn kit_file(&self, path: &Path) -> Result<Vec<u8>> {
        fs::read(path).map_err(|source| Error::File {
            path: path.display().to_string(),
            source,
        })
    }
    pub fn defer(
        &mut self,
        phase: Phase,
        action: impl FnOnce(&mut Ctx<'_, '_>) -> Result<()> + 'static,
    ) -> Result<()> {
        if phase <= self.phase {
            return Err(Error::Invalid(format!(
                "操作 {} 不能调度已运行阶段",
                self.source.operation
            )));
        }
        self.steps
            .entry(phase)
            .or_default()
            .push((self.source.clone(), Box::new(action)));
        Ok(())
    }
    pub fn staged_xml(&mut self, path: &str) -> Result<Vec<u8>> {
        match self.read(path) {
            Err(Error::Missing(_)) => {
                let norm = rage::rpf::normalize_path(path)?;
                let donor = norm
                    .strip_prefix("update.rpf/common/")
                    .filter(|path| {
                        path.ends_with(".xml")
                            && !path.split('/').any(|part| part.ends_with(".rpf"))
                    })
                    .ok_or_else(|| Error::Missing(path.into()))?;
                let bytes = self.vfs.read(&format!("common.rpf/{donor}"))?;
                self.stage(path, bytes.clone())?;
                Ok(bytes)
            }
            result => result,
        }
    }
    pub fn stage_file(&mut self, path: &str, file: &Path) -> Result<()> {
        let mut bytes = self.kit_file(file)?;
        let name = rage::rpf::normalize_path(path)?;
        if let Some(number) = name
            .rsplit('/')
            .next()
            .unwrap_or("")
            .strip_prefix("timecycle_mods_")
            .and_then(|tail| tail.strip_suffix(".xml"))
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
            && let Some(original) = self.original(path)?
        {
            bytes = rage::text::merge_timecycle_modifiers(&bytes, &original)?;
        }
        let source = self.target_source(path, Some(file));
        self.vfs.stage(path, bytes, source)
    }

    pub fn replace_file(&mut self, path: &str, file: &Path) -> Result<()> {
        let source = self.target_source(path, Some(file));
        self.vfs.replace(path, self.kit_file(file)?, source)
    }

    fn target_source(&self, path: &str, file: Option<&Path>) -> Source {
        let normalized = rage::rpf::normalize_path(path).ok();
        let matching: Vec<_> = self
            .kits
            .iter()
            .filter(|kit| self.source.kits.contains(&kit.id))
            .filter(|kit| {
                if self.source.operation == "trees" {
                    return file.is_some_and(|file| file.starts_with(&kit.dir));
                }
                kit.config
                    .get(self.source.operation)
                    .and_then(Value::as_object)
                    .is_some_and(|cfg| {
                        normalized.as_ref().is_some_and(|path| {
                            cfg.keys().any(|key| {
                                rage::rpf::normalize_path(key).is_ok_and(|key| key == *path)
                            })
                        })
                    })
            })
            .map(|kit| kit.id.clone())
            .collect();
        if matching.is_empty() {
            self.source.clone()
        } else {
            Source {
                operation: self.source.operation,
                kits: matching,
            }
        }
    }
}
