use std::path::PathBuf;

use thiserror::Error;

/// Errors produced when loading, validating, or resolving kits and features.
#[derive(Debug, Error)]
pub enum KitError {
    #[error("读取文件失败（{path}）：{source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON 解析失败（{path}）：{source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("无效的 kit 标识：{0}")]
    InvalidKitId(String),

    #[error("组件数据路径无效：{0}")]
    InvalidDataPath(String),

    #[error("无效的 kit 配置对象：{0}")]
    InvalidKitConfig(String),

    #[error("无效的本地化字段 {field}：{kit_id}")]
    InvalidLocalizedField { kit_id: String, field: &'static str },

    #[error("webText 必须是有效的翻译文件路径：{0}")]
    InvalidWebText(String),

    #[error("重复的 kit 标识：{0}")]
    DuplicateKitId(String),

    #[error("重复的参数标识：{0}")]
    DuplicateParamId(String),

    #[error("字号参数无效（85–115%，步长 5）：{0}")]
    InvalidFontSizePercent(String),

    #[error("{label}：开关参数只接受 0 或 1")]
    InvalidSwitchValue { label: String },

    #[error("{label} 的数值无效：{value}")]
    InvalidNumberValue { label: String, value: String },

    #[error("{label} 的颜色值无效：{value}")]
    InvalidColorValue { label: String, value: String },

    #[error("{label}：至少选一项，并且只能选列表里有的")]
    InvalidChoices { label: String },

    #[error("{label}：需要车型名列表")]
    InvalidVehicleList { label: String },

    #[error("自定义颜色：{0}")]
    InvalidVehicleColors(String),

    #[error("车辆外观：{0}")]
    InvalidVehicleStyles(String),

    #[error("{label}：{detail}")]
    InvalidStats { label: String, detail: String },

    #[error("不支持的生成器：{0}")]
    UnsupportedGenerator(String),

    #[error("生成器执行失败（{generator}）：{message}")]
    GeneratorFailed { generator: String, message: String },

    #[error("--set 参数格式应为 名称=值")]
    InvalidCliSetSyntax,

    #[error("--set：没有叫 {name} 的参数，可用：{available}")]
    UnknownCliParam { name: String, available: String },

    #[error("--set {name}：要写成 {min}～{max} 之间的数")]
    CliNumberOutOfRange { name: String, min: f64, max: f64 },

    #[error("--set {name}：颜色要写成 R,G,B（0～255）或 #RRGGBB")]
    InvalidCliColor { name: String },

    #[error("{kind}：无法读取 JSON")]
    InvalidCliJson { kind: &'static str },

    #[error("重复的功能页：{0}")]
    DuplicateFeaturePage(String),

    #[error("重复的功能项：{0}")]
    DuplicateFeatureItem(String),

    #[error("重复的颜色项：{0}")]
    DuplicateColorItem(String),

    #[error("颜色参数不匹配：{item_id} / {param}")]
    ColorParamMismatch { item_id: String, param: String },

    #[error("无效的条件表达式：{0}")]
    InvalidConditionExpr(String),

    #[error("无效的 kit-text.json 格式：{0}")]
    InvalidKitText(String),

    #[error("所选功能无法安装：\n{}", .0.join("\n"))]
    Conflicts(Vec<String>),
}
