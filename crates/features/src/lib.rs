//! Kit operations grouped by domain.
//! May depend on engine. Operations share lower-layer APIs.

mod archive;
mod catalog;
pub use catalog::op_catalog;
mod generators;
mod light_style;
mod runner;
mod style_glyphs;
mod support;
mod text;
mod worker;

pub use archive::{RootFileEntry, collect_root_entries};
pub use runner::{
    compose_home, full_registry, original_inputs, prepare_kits, schedule_font_custom,
};
pub use style_glyphs::{GlyphError, StyleGlyphs};
pub use worker::compose_worker_config;

pub const REGISTRY: engine::ops::Registry = engine::register_ops![
    text::Pickups,
    text::Weapons,
    text::Handling,
    text::Gxt2Set,
    archive::ReplaceFiles,
    texture::TexTint,
    texture::TexClear,
    text::HudColors,
    text::XmlAll,
    text::XmlAttr,
    text::XmlScale,
    text::PoolSizes,
    text::TextAll,
    text::XmlValues,
    archive::Trees,
    archive::Files,
    archive::RootFiles,
    archive::RootTrees,
    timecycle::TcCopy,
    timecycle::TcSet,
    timecycle::TcRow,
    timecycle::TcMul,
    timecycle::TcTint,
    timecycle::TcColumns,
    timecycle::TcVanilla,
    timecycle::TcNight,
    text::CloudDensity,
    text::Weathers,
    timecycle::TcModFrom,
    timecycle::TcModSet,
    timecycle::TcModAdd,
    timecycle::TcModVanilla,
    timecycle::TcModStrip,
    timecycle::TcModClear,
    timecycle::TcModWarm,
    pso::PsoFloats,
    pso::PsoMul,
    traffic::PopVehicles,
    traffic::CarStyles,
    archive::Mounts,
    archive::RpfReplace,
    light_style::LightStyle,
];

mod timecycle;

mod pso;

mod gfx;

mod texture;

pub mod traffic;

pub mod font_custom;

mod legacy {
    //! Legacy composition configuration keys.
}
