//! The installer's kit catalog: kits under `home/kits` with the bundled translation table.

use std::{
    path::Path,
    sync::{Arc, OnceLock},
};

use engine::kit::{self, Kit, KitError, KitTextTable};
use rage::crypto::NgKeys;

use crate::{
    error::InstallError,
    license::{is_restricted, unlocked},
};

/// The three key files the installer needs, in the order Node lists them (`$r`).
pub const KEY_FILES: [&str; 3] = [
    "gtav_hash_lut.dat",
    "gtav_ng_key.dat",
    "gtav_ng_decrypt_tables.dat",
];

/// Translations of kit names and descriptions bundled with the installer (`kitText191`).
pub fn kit_text() -> &'static KitTextTable {
    static TABLE: OnceLock<KitTextTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        KitTextTable::from_json_str(include_str!("../data/kit-text.json")).unwrap_or_default()
    })
}

/// Loads every kit under `kits_dir` sorted by order, rejecting duplicate kit or parameter ids (`Mt`).
/// Restricted kits are left out unless the home around `kits_dir` is unlocked.
pub fn load_kits(kits_dir: &Path) -> Result<Vec<Kit>, KitError> {
    let mut kits = kit::scan_kits_dir(kits_dir, Some(kit_text()))?;
    if !kits_dir.parent().is_some_and(unlocked) {
        kits.retain(|kit| !is_restricted(&kit.id));
    }
    Ok(kits)
}

/// Loads the NG keys from the explicit container, the test override, the legacy installer next to
/// `home`, or the key directories, in that order.
pub fn load_keys(home: &Path, container: Option<&Path>) -> Result<Arc<NgKeys>, InstallError> {
    crate::transaction::load_keys(home, container).map(Arc::new)
}
