//! Font parsing, SFNT validation, outline conversion, scaling, coverage, and SVG preview.
//! May depend on rage.

mod coverage;
mod error;
mod face;
mod glyph;
mod inspect;
mod outline;

pub use coverage::{
    CoverageRow, PLATFORM_SAMPLES, PLATFORMS, compute_platform_coverage, is_blank_allowed,
    missing_required_chars,
};
pub use error::FontError;
pub use face::{CharOutline, DEFAULT_NOMINAL, FontFace, FontMetadata};
pub use glyph::{
    FontScaleConfig, GlyphPreviewResponse, GlyphTransform, contours_to_svg_path, is_cjk_code,
    is_latin_code, transform_outline,
};
pub use inspect::{FontInspection, FontType, MAX_FONT_BYTES, MIN_FONT_BYTES, inspect_font};
pub use outline::{
    BBox, Contour, GlyphOutline, MAX_OUTLINE_COORD, MAX_OUTLINE_POINTS, Point, Segment,
    compute_bbox, validate_outline_limits,
};
