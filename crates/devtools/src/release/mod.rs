mod prepare;
mod publish;

pub use prepare::prepare;
pub use publish::publish;

use std::{
    path::PathBuf,
    process::{Command, Output},
};

use crate::{Result, invalid};

pub struct Options {
    pub dir: PathBuf,
    pub version: String,
    pub out: PathBuf,
    pub key: PathBuf,
    pub previous: Option<String>,
    pub notes: Option<PathBuf>,
    pub exclude: Vec<String>,
    pub tag: Option<String>,
    pub blob_base: Option<String>,
    pub no_readme: bool,
    pub required: bool,
}

fn gh(args: &[&str]) -> Result<Output> {
    Command::new("gh")
        .args(args)
        .args(["-R", update::DEFAULT_REPO])
        .output()
        .map_err(|err| invalid(format!("无法执行 gh：{err}")))
}

fn absent(output: &Output) -> bool {
    let err = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    ["release not found", "no assets", "not found"]
        .iter()
        .any(|msg| err.contains(msg))
}

fn gh_error(output: &Output) -> crate::Error {
    invalid(format!(
        "gh 执行失败（{}）：{}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}
