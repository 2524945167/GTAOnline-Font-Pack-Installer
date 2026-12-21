use thiserror::Error;

/// Errors returned by update manifest verification, download, and apply stages.
#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("读取或写入文件失败：{0}")]
    Io(#[from] std::io::Error),

    #[error("更新清单签名校验失败，已忽略")]
    InvalidSignature,

    #[error("内置公钥格式无效")]
    InvalidPublicKey,

    #[error("更新清单格式不对")]
    InvalidManifestFormat,

    #[error("更新清单里有无效文件：{0}")]
    InvalidManifestFile(String),

    #[error("更新清单里有无效路径：{0}")]
    InvalidManifestPath(String),

    #[error("只允许 https")]
    HttpsRequired,

    #[error("跳转次数过多")]
    TooManyRedirects,

    #[error("等待响应头超时")]
    ConnectTimeout,

    #[error("下载无进展超时")]
    IdleTimeout,

    #[error("清单过大")]
    ManifestTooLarge,

    #[error("GitHub 上还没有发布版本")]
    ReleaseNotFound,

    #[error("服务器返回 {0}")]
    HttpStatus(u16),

    #[error("网络请求失败：{0}")]
    Network(String),

    #[error("服务器返回的续传范围无效")]
    InvalidContentRange,

    #[error("{0} 下载大小超出清单")]
    OversizeDownload(String),

    #[error("{0} 下载不完整")]
    IncompleteDownload(String),

    #[error("{0} 下载后校验不一致")]
    HashMismatch(String),

    #[error("已取消下载")]
    Cancelled,

    #[error("更新还没下载完")]
    NotReady,

    #[error("当前任务完成后再更新")]
    Busy,

    #[error("授权令牌无效")]
    InvalidLicense,
}
