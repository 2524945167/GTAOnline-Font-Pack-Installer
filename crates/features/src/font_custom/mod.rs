mod assets;
mod catalog;
mod compose_faces;
mod face;
mod generate;
mod imports;
pub(crate) mod operation;
mod preview;
mod recipe;
mod resolver;

use std::{
    io,
    path::{Path, PathBuf},
};

pub use catalog::{Catalog, catalog};
pub use generate::{Generated, GeneratedFile, Plan, PlanRequest};
pub use imports::{FontRecord, RemoveRequest, Removed, import, list_imports, remove};
pub use preview::{GlyphRequest, GlyphResponse};
pub use recipe::{Choice, Recipe, SizeOptions, Source, validate_recipe};
pub use resolver::FontCustom;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("该字体正在被当前已安装的自定义字体配方使用。请先应用不引用此字体的配方，再删除。")]
    FontInUse,
    #[error("字体文件操作失败：{path}：{source}")]
    File { path: PathBuf, source: io::Error },
    #[error("导入字体格式或许可无效：{0}")]
    Font(#[from] fontkit::FontError),
    #[error(transparent)]
    Gfx(#[from] rage::gfx::Error),
    #[error(transparent)]
    Archive(#[from] rage::rpf::Error),
    #[error(transparent)]
    Baseline(#[from] engine::baseline::BaselineError),
    #[error("字体配置 JSON 无效：{0}")]
    Json(#[from] serde_json::Error),
}

type Result<T> = std::result::Result<T, Error>;

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

fn at<T>(path: &Path, result: io::Result<T>) -> Result<T> {
    result.map_err(|source| Error::File {
        path: path.into(),
        source,
    })
}

fn js_round(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

fn digest(bytes: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
