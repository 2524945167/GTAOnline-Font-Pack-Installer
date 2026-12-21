use std::path::PathBuf;

use thiserror::Error;

/// Errors produced by installation transactions, recovery, cache, restore, and `.gtakit` import.
#[derive(Debug, Error)]
pub enum InstallError {
    #[error("文件读写失败（{path}）：{source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON 序列化或解析失败（{path}）：{source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("不支持的语言：{0}")]
    UnsupportedLanguage(String),

    #[error("找不到游戏目录，请手动指定")]
    GameDirNotFound,

    #[error("游戏目录里没有 {0}")]
    MissingGameFile(String),

    #[error(
        "游戏里的 {rel} 不是 {build} 版原版，安装器也没有它的备份。请在 Steam 里“验证游戏文件完整性”，恢复原版后再运行"
    )]
    MissingVanillaAsset { rel: String, build: &'static str },

    #[error("自定义字体需要构建号 {build} 的原版 update.rpf 备份")]
    FontBaselineMissing { build: &'static str },

    #[error("自定义字体：原版 update.rpf 备份与构建号 {build} 不匹配")]
    FontBaselineMismatch { build: &'static str },

    #[error("原版校验线程异常：{0}")]
    WorkerJoin(String),

    #[error("游戏或启动器正在运行（{}），请先关闭后再试", .0.join("、"))]
    GameRunning(Vec<String>),

    #[error(transparent)]
    Kit(#[from] engine::kit::KitError),

    #[error(transparent)]
    Ops(#[from] engine::ops::Error),

    #[error(transparent)]
    Compose(#[from] engine::compose::Error),

    #[error(transparent)]
    Crypto(#[from] rage::crypto::Error),

    #[error(transparent)]
    Zip(#[from] rage::zip::Error),

    #[error("{0}")]
    InvalidRequest(String),

    #[error("缺少 {0} 的原版备份，无法还原")]
    BackupMissing(String),

    #[error("{0} 的备份不完整或已被修改")]
    BackupCorrupt(String),

    #[error("生成的输出缺少 {0}，未改动游戏文件")]
    IncompleteOutput(String),

    #[error("增量写入恢复失败：{0}")]
    JournalRecovery(String),

    #[error("无效的扩展包：{0}")]
    InvalidGtakit(String),

    #[error("路径超出允许范围：{0}")]
    UnsafePath(String),
}

impl From<engine::baseline::BaselineError> for InstallError {
    fn from(err: engine::baseline::BaselineError) -> Self {
        match err {
            engine::baseline::BaselineError::Io { path, source } => Self::Io { path, source },
            engine::baseline::BaselineError::FontBaselineMissing { build } => {
                Self::FontBaselineMissing { build }
            }
            engine::baseline::BaselineError::FontBaselineMismatch { build } => {
                Self::FontBaselineMismatch { build }
            }
            engine::baseline::BaselineError::WorkerJoin(msg) => Self::WorkerJoin(msg),
        }
    }
}
