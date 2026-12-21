use std::{fs, io, path::Path};

pub mod font;
mod icon;
pub mod keys;
pub mod kit;
pub mod license;
pub mod release;
pub mod rpf;
pub mod traffic;

pub use icon::generate as icon;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("文件操作失败：{0}")]
    Io(#[from] io::Error),
    #[error("JSON 无效：{0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Rpf(#[from] rage::rpf::Error),
    #[error(transparent)]
    Keys(#[from] rage::crypto::Error),
    #[error(transparent)]
    Pso(#[from] rage::pso::Error),
    #[error(transparent)]
    Gfx(#[from] rage::gfx::Error),
    #[error(transparent)]
    Zip(#[from] rage::zip::Error),
    #[error(transparent)]
    Kit(#[from] engine::kit::KitError),
    #[error(transparent)]
    Update(#[from] update::UpdateError),
    #[error("图像处理失败：{0}")]
    Image(#[from] image::ImageError),
    #[error("{0}")]
    Invalid(String),
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

fn walk_files(root: &Path, skip: &impl Fn(&str) -> bool) -> Result<Vec<String>> {
    fn walk(
        dir: &Path,
        prefix: &str,
        skip: &impl Fn(&str) -> bool,
        out: &mut Vec<String>,
    ) -> Result<()> {
        let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by(|a, b| {
            a.file_name()
                .to_string_lossy()
                .encode_utf16()
                .cmp(b.file_name().to_string_lossy().encode_utf16())
        });
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("文件名无法转换为 Unicode"))?;
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if skip(&path) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(&entry.path(), &path, skip, out)?;
            } else if kind.is_file() {
                out.push(path);
            }
        }
        Ok(())
    }

    let mut out = Vec::new();
    walk(root, "", skip, &mut out)?;
    Ok(out)
}
