//! Run the frozen Node composer and expose the contract for Rust parity tests.

mod compare;
mod diff;
mod fixture;
#[cfg(test)]
mod p1;

pub use compare::{ArchiveComparison, CompareError, RpfComparator, compare_archives};
pub use diff::{Diff, run_diff};

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use serde::Deserialize;
use thiserror::Error;

pub(crate) use fixture::is_reparse_point;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    node_repo: PathBuf,
    installer_home: PathBuf,
    container: PathBuf,
    game: PathBuf,
    temp_root: PathBuf,
}

impl Config {
    /// Load the committed configuration, then apply environment overrides.
    pub fn load(workspace: &Path) -> Result<Self, Error> {
        let path = env::var_os("RUST_ORACLE_CONFIG")
            .map_or_else(|| workspace.join("xtask/oracle.json"), PathBuf::from);
        let mut config: Self = read_json(&path)?;
        for (name, value) in [
            ("RUST_ORACLE_NODE_REPO", &mut config.node_repo),
            ("RUST_ORACLE_INSTALLER_HOME", &mut config.installer_home),
            ("RUST_ORACLE_CONTAINER", &mut config.container),
            ("RUST_GAME", &mut config.game),
            ("RUST_ORACLE_TEMP_ROOT", &mut config.temp_root),
        ] {
            if let Some(setting) = env::var_os(name) {
                *value = setting.into();
            }
            *value = at(value, std::path::absolute(&*value))?;
        }
        Ok(config)
    }
}

pub struct Request {
    pub kits: Vec<String>,
    /// Node CLI spelling, one name=value pair per item.
    pub parameters: Vec<String>,
    /// Limit the fixture catalog to the requested IDs for isolated operation tests.
    pub requested_kits_only: bool,
}

/// Materialized paths for a single run. An untouched update2 uses the baseline.
pub struct Archives {
    pub update: PathBuf,
    pub update2: PathBuf,
    pub cache: PathBuf,
    pub update2_generated: bool,
}

impl Archives {
    pub fn paths(&self) -> [(&'static str, &Path); 3] {
        [
            ("update.rpf", &self.update),
            ("update2.rpf", &self.update2),
            ("rpf.cache", &self.cache),
        ]
    }
}

pub struct NodeRun {
    pub directory: PathBuf,
    pub home: PathBuf,
    pub game: PathBuf,
    pub archives: Archives,
    pub elapsed: Duration,
}

/// Compose the same selection against the isolated vanilla inputs.
pub trait RustComposer {
    type Error: std::error::Error;

    fn compose(
        &self,
        request: &Request,
        home: &Path,
        game: &Path,
        output: &Path,
    ) -> Result<Archives, Self::Error>;
}

#[derive(Debug)]
pub struct EntryDifference {
    pub archive: String,
    /// Include nested archive names in the entry path.
    pub entry: String,
    pub detail: String,
}

/// Compare decoded entries and cache records, ignoring permitted layout differences.
pub trait LogicalComparator {
    type Error: std::error::Error;

    fn compare(
        &self,
        expected: &Archives,
        actual: &Archives,
    ) -> Result<Vec<EntryDifference>, Self::Error>;
}

pub fn run_node(config: &Config, request: &Request) -> Result<NodeRun, Error> {
    if request.kits.is_empty() || request.kits.iter().any(|id| id.trim().is_empty()) {
        return Err(Error::Invalid("至少指定一个非空 kit ID".into()));
    }
    let cli = config.node_repo.join("installer-1914/dev/cli.cjs");
    fixture::require_file(&cli)?;
    fixture::require_file(&config.container)?;

    let directory = fixture::new_run(&config.temp_root)?;
    let home = directory.join("home");
    let game = directory.join("game");
    let output = directory.join("out");
    let temp = directory.join("tmp");
    let log = directory.join("node.log");
    fixture::prepare(config, request, &home, &game)?;
    at(&temp, fs::create_dir(&temp))?;

    let mut command = Command::new("node");
    command
        .current_dir(&directory)
        .env("FONTPACK_DEV_OUT", directory.join("installer-dev.cjs"))
        .env("NODE_DISABLE_COMPILE_CACHE", "1")
        .env("TEMP", &temp)
        .env("TMP", &temp)
        .env("TMPDIR", &temp)
        .arg(cli)
        .arg(&home)
        .arg(&config.container)
        .arg("--game")
        .arg(&game)
        .arg(format!("--kits={}", request.kits.join(",")))
        .args(
            request
                .parameters
                .iter()
                .map(|value| format!("--set={value}")),
        )
        .arg("--out")
        .arg(&output);
    let start = Instant::now();
    let result = at(Path::new("node"), command.output())?;
    let elapsed = start.elapsed();
    let mut logs = result.stdout;
    logs.extend(result.stderr);
    at(&log, fs::write(&log, &logs))?;
    if !result.status.success() {
        return Err(Error::Node {
            log,
            status: result.status,
        });
    }
    let archives = node_archives(&output, &game)?;
    Ok(NodeRun {
        directory,
        home,
        game,
        archives,
        elapsed,
    })
}

fn node_archives(output: &Path, game: &Path) -> Result<Archives, Error> {
    let update = output.join("mods/update/update.rpf");
    let generated_update2 = output.join("mods/update/update2.rpf");
    let cache = output.join("rpf.cache");
    let (update2, update2_generated) = match fs::symlink_metadata(&generated_update2) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            (game.join("update/update2.rpf"), false)
        }
        result => {
            at(&generated_update2, result)?;
            (generated_update2, true)
        }
    };
    for path in [&update, &update2, &cache] {
        fixture::require_file(path)?;
    }
    Ok(Archives {
        update,
        update2,
        cache,
        update2_generated,
    })
}

pub fn clean(config: &Config, run_id: &str) -> Result<(), Error> {
    fixture::clean(&config.temp_root, run_id)
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("文件操作失败 {path}\n{source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("JSON 读取或写入失败 {path}\n{source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{0}")]
    Invalid(String),
    #[error("Node CLI 合成失败（{status}），日志位于 {log}")]
    Node {
        log: PathBuf,
        status: std::process::ExitStatus,
    },
}

fn at<T>(path: &Path, result: io::Result<T>) -> Result<T, Error> {
    result.map_err(|source| Error::Io {
        path: path.into(),
        source,
    })
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, Error> {
    let bytes = at(path, fs::read(path))?;
    serde_json::from_slice(&bytes).map_err(|source| Error::Json {
        path: path.into(),
        source,
    })
}
