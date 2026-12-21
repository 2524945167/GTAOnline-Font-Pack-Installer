//! Kit metadata, features, parameter normalization, selection rules, migration, and config merge.

mod cli_params;
mod error;
mod features;
mod locale;
mod merge;
mod model;
mod params;
mod parse;
mod paths;
mod scan;
mod select;
mod stats;
mod ui;
mod vehicle_params;

pub use cli_params::parse_cli_set_arg;
pub use error::KitError;
pub use features::{
    ConditionExpr, FeatureChild, FeatureItem, FeatureItemType, FeatureOption, FeaturePage,
    Features, KitsBy, is_hidden, is_locked, option_kits_present, parse_features_str,
    safe_load_features, safe_parse_features, validate_features,
};
pub use locale::{KitTextTable, Locale, LocalizedText, LocalizedTip};
pub use merge::{MergeResult, collect_target_paths, merge_and_validate};
pub use model::{
    ALLOWED_OPS, GeneratorKind, INSTALLER_COMPAT_VERSION, Kit, ParamDef, ParamOption, ParamType,
    Placement, PlacementKind, check_compatibility, is_valid_kit_id, version_exceeds,
};
pub use params::{
    ConfigGenerator, NightBaseline, NoopGenerator, apply_params, normalize_color, normalize_switch,
    parse_color_str, parse_color_value, validate_font_size_percent, validate_selected_font_sizes,
};
pub use parse::{IMPORTED_FILE, parse_kit_json};
pub use scan::{load_kit_from_dir, scan_kits_dir, validate_registry};
pub use select::{migrate_replaces, select_cli, select_fresh, select_gui};
pub use stats::{StatEdit, StatEdits, StatField, handling_fields, validate_stats, weapon_fields};
pub use ui::{Ordered, features_for_ui, params_for_ui};
pub use vehicle_params::{
    ColorSlot, CustomVehicleColor, MAX_CUSTOM_COLORS, MAX_STYLE_COLORS, MAX_VEHICLE_LIST,
    PLATE_COUNT, VehicleStyleEntry, validate_vehicle_colors, validate_vehicle_list,
    validate_vehicle_styles,
};
