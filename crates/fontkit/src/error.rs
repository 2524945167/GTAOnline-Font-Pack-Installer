use std::path::PathBuf;

use thiserror::Error;

/// Errors produced when inspecting, parsing, or converting TTF/OTF fonts.
#[derive(Debug, Error)]
pub enum FontError {
    #[error("读取字体文件失败（{path}）：{source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("字体文件大小无效（需在 12 字节至 32 MiB 之间）")]
    InvalidFileSize,

    #[error("仅支持单体静态 TrueType 或 CFF OpenType 字体")]
    UnsupportedFontFormat,

    #[error("SFNT 目录结构无效")]
    InvalidSfntDirectory,

    #[error("SFNT 表无效：{0}")]
    InvalidSfntTable(String),

    #[error("不支持可变字体、彩色字体或位图字体")]
    UnsupportedFontFeatures,

    #[error("缺少或截断的 SFNT 表：{0}")]
    MissingOrTruncatedTable(String),

    #[error("缺少受支持的轮廓表")]
    MissingOutlineTables,

    #[error("SFNT 单位或字形数量无效")]
    InvalidUnitsOrGlyphCount,

    #[error("解析字体失败：{0}")]
    ParseFailed(String),

    #[error("该字体未提供 BMP 字形轮廓")]
    NoBmpGlyphs,

    #[error("导入字体轮廓坐标超出紧凑字体限制")]
    OutlineCoordinateLimit,

    #[error("导入字体轮廓复杂度超出限制")]
    OutlineComplexityLimit,

    #[error("字号缩放比例无效（需为 85–115 且步长为 5）：{0}")]
    InvalidScalePercent(u32),
}
