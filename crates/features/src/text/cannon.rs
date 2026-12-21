//! The LAZER and Hydra cannon. Online the game weakens it by its weapon name, so unlocking it means
//! mounting a weapon no vehicle uses, turned into an exact copy.

use std::ops::Range;

use engine::ops::{Ctx, Error, Result};
use rage::weapons;

use crate::support::edit_text;

pub const UNLOCK: &str = "cannonUnlock";
const TABLE: &str = "update.rpf/common/data/ai/weapons.meta";
const WEAKENED: &str = "VEHICLE_WEAPON_PLAYER_LAZER";
const UNUSED: &str = "VEHICLE_WEAPON_PLAYER_HUNTER";

/// Runs after the weapon edits, so the copy carries them.
pub fn copy(cx: &mut Ctx<'_, '_>) -> Result<()> {
    edit_text(cx, TABLE, copy_into_unused)
}

fn copy_into_unused(content: &mut String) -> Result<()> {
    let entries = weapons::entries(content);
    let find = |name: &str| {
        entries
            .iter()
            .find(|entry| entry.0 == name)
            .map(|entry| entry.1.clone())
            .ok_or_else(|| Error::Invalid(format!("handling：武器表里没有 {name}")))
    };
    let copy = content[find(WEAKENED)?].replace(WEAKENED, UNUSED);
    content.replace_range(find(UNUSED)?, &copy);
    Ok(())
}

/// Where a vehicle's text names the weakened cannon, and what to put there.
pub fn remount(content: &str, entry: Range<usize>) -> Option<(Range<usize>, String)> {
    let at = entry.start + content[entry].find(&format!(">{WEAKENED}<"))? + 1;
    Some((at..at + WEAKENED.len(), UNUSED.to_owned()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{copy_into_unused, remount};

    #[test]
    fn the_unused_weapon_becomes_a_copy() {
        let item = |name: &str, range: u32| {
            format!(
                "<Item type=\"CWeaponInfo\"><Name>{name}</Name><WeaponRange value=\"{range}\"/></Item>"
            )
        };
        let (a, b) = (
            "VEHICLE_WEAPON_PLAYER_HUNTER",
            "VEHICLE_WEAPON_PLAYER_LAZER",
        );
        let mut table = item(a, 120) + &item(b, 180);
        copy_into_unused(&mut table).unwrap();
        assert_eq!(table, item(a, 180) + &item(b, 180));

        let vehicle = "<Item>VEHICLE_WEAPON_PLAYER_LAZER</Item>";
        let (at, name) = remount(vehicle, 0..vehicle.len()).unwrap();
        assert_eq!((&vehicle[at], name.as_str()), (b, a));
    }
}
