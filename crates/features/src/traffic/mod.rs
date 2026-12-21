//! Traffic, dispatch, vehicle appearance, and catalog APIs.

mod ambient_meta;
mod car_styles;
mod catalog;
mod colors;
mod config;
mod cops_dispatch;
mod dlc_patch;
mod group_plan;
mod pop_groups;
mod pop_vehicles;
mod style_pso;
mod style_xml;

pub use car_styles::CarStyles;
pub use catalog::{
    DlcPresence, dlc_presence, traffic_catalog, traffic_dispatch_catalog, vehicle_appearance,
    vehicle_catalog,
};
pub use config::build_traffic_cars_config;
pub use pop_vehicles::PopVehicles;
