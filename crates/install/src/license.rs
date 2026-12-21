//! Features that change the game balance only load in red mode or when the installer folder holds an
//! authorization token. Red mode without a token always installs the session lock, so those players
//! stay out of public sessions. Components made in the studio have their own ids and are never affected.

use std::{fs, path::Path};

use engine::kit::{self, Kit};
use serde_json::json;
use update::{DEFAULT_PUBLIC_KEY_B64, License};

use crate::{error::InstallError, settings::load_red_mode};

/// Ids of the restricted kits, the author's own ones included.
const RESTRICTED: &[&str] = &[
    "underwater-clear",
    "underwater-clear-vanilla",
    "underwater-superclean-visualv",
    "tweak-night",
    "tweak-fog",
    "tweak-fog-vanilla",
    "tweak-fog-casino",
    "clouds-night",
    "clouds-sunny",
    "clouds-pro",
    "traffic-none",
    "traffic-custom",
    "traffic-variant-nm",
    "traffic-variant-exotic",
    "traffic-vigilante-only",
    "traffic-cars-custom",
    "camshake-custom",
    "vehicle-handling",
    "weapon-stats",
    "weather-set",
    "all-vehicles-snow-grip",
    "vigilante-snow-grip",
    "lazer-cannon-restore",
    "lazer-range-180",
    "lazer-gun-test",
    "mk2-explosive-test",
    "bike-skydive-restore",
    "bike-jump-no-tumble",
];

pub fn is_restricted(id: &str) -> bool {
    RESTRICTED.contains(&id)
}

/// Ids of revoked tokens, written by the key manager.
const REVOKED: &str = include_str!("revoked.txt");

/// The token file, next to the installer program. Release packages always leave it out.
pub const LICENSE_FILE: &str = "key.txt";

/// The valid token in `home`, if any.
pub fn load_license(home: &Path) -> Option<License> {
    let token = fs::read_to_string(home.join(LICENSE_FILE)).ok()?;
    License::read(token.trim_start_matches('\u{feff}'), DEFAULT_PUBLIC_KEY_B64)
        .ok()
        .filter(|license| !REVOKED.lines().any(|id| id == license.id))
}

/// Whether `home` may load the restricted kits.
pub fn unlocked(home: &Path) -> bool {
    load_red_mode(home) || load_license(home).is_some()
}

/// Rejects a package of a restricted kit unless `home` is unlocked.
pub(crate) fn check_package(home: &Path, id: &str) -> Result<(), InstallError> {
    if is_restricted(id) && !unlocked(home) {
        return Err(InstallError::InvalidRequest(
            "这个组件只能在红玩模式下安装：请先在设置里打开红玩模式".into(),
        ));
    }
    Ok(())
}

pub const SESSION_LOCK: &str = "session-lock";

/// Whether the next install of `home` adds the session lock.
pub fn needs_session_lock(home: &Path) -> bool {
    load_red_mode(home) && load_license(home).is_none()
}

/// The hidden kit behind the session lock. Public sessions compare `visualsettings.dat` byte for byte,
/// so one extra tab in its first comment keeps the game out of them without changing anything on
/// screen, and every red mode player carries the same bytes.
pub(crate) fn session_lock_kit(home: &Path) -> Result<Kit, InstallError> {
    let raw = json!({
        "id": SESSION_LOCK,
        "name": "战局锁",
        "config": { "textAll": { "update.rpf/common/data/visualsettings.dat": {
            "# Visual Configuration Table": "# Visual Configuration Table\t"
        } } }
    });
    Ok(kit::parse_kit_json(raw, home.join("kits"), None)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn restricted_kits_need_a_token_and_studio_kits_do_not() {
        let home = tempfile::tempdir().unwrap();
        let kits = home.path().join("kits");
        for (dir, id) in [
            ("visual/tweak-fog", "tweak-fog"),
            ("custom/my-fog", "my-fog"),
        ] {
            let dir = kits.join(dir);
            fs::create_dir_all(&dir).unwrap();
            let raw = format!(r#"{{"id":"{id}","name":"{id}","config":{{}}}}"#);
            fs::write(dir.join("kit.json"), raw).unwrap();
        }
        let loaded: Vec<_> = crate::load_kits(&kits)
            .unwrap()
            .into_iter()
            .map(|kit| kit.id)
            .collect();
        assert_eq!(loaded, ["my-fog"]);
        assert!(check_package(home.path(), "tweak-fog").is_err());
        assert!(check_package(home.path(), "my-fog").is_ok());
        let request = crate::InstallRequest {
            home_dir: home.path().to_path_buf(),
            game_dir: home.path().join("game"),
            kit_ids: vec!["tweak-fog".into()],
            extra_kits: Vec::new(),
            params: Default::default(),
            locale: Default::default(),
            vanilla_dir: None,
            key_container: None,
            product_version: None,
            skip_process_check: true,
            verify_game_files: true,
            crash_point: None,
        };
        let refused = crate::install(&request, None).unwrap_err().to_string();
        assert!(refused.contains("tweak-fog"), "{refused}");
        fs::write(home.path().join(LICENSE_FILE), "not.a-token").unwrap();
        assert!(load_license(home.path()).is_none());
    }

    #[test]
    fn red_mode_unlocks_the_restricted_kits_behind_the_session_lock() {
        let home = tempfile::tempdir().unwrap();
        assert!(!unlocked(home.path()) && !needs_session_lock(home.path()));
        assert!(check_package(home.path(), "weapon-stats").is_err());
        crate::set_red_mode(home.path(), true).unwrap();
        assert!(unlocked(home.path()) && needs_session_lock(home.path()));
        assert!(check_package(home.path(), "weapon-stats").is_ok());
        assert_eq!(session_lock_kit(home.path()).unwrap().id, SESSION_LOCK);
        crate::set_red_mode(home.path(), false).unwrap();
        assert!(!unlocked(home.path()) && !needs_session_lock(home.path()));
    }
}
