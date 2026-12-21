use std::collections::BTreeSet;

use super::model::Kit;

/// Migrates legacy installed kit ids using `kit.replaces` (`Kn` in Node).
/// Triggers only against the original `installed` set, removes replaced ids not present in `kits`,
/// preserves ids still present in `kits`, and appends each replacement kit id without duplicates.
pub fn migrate_replaces(kits: &[Kit], installed: &[String]) -> Vec<String> {
    let orig: BTreeSet<&str> = installed.iter().map(String::as_str).collect();
    let known: BTreeSet<&str> = kits.iter().map(|k| k.id.as_str()).collect();

    let mut out: Vec<String> = Vec::new();
    for id in installed {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }

    for kit in kits {
        if kit.replaces.iter().any(|old| orig.contains(old.as_str())) {
            for old in &kit.replaces {
                if !known.contains(old.as_str()) {
                    out.retain(|id| id != old);
                }
            }
            if !out.contains(&kit.id) {
                out.push(kit.id.clone());
            }
        }
    }
    out
}

/// CLI kit selection (`Zn` in Node).
/// - `explicit = Some(ids)`: uses explicit list; if `"all"` is included, adds all non-exclusive kits plus explicit ids.
/// - `explicit = None`: uses `installed` when `Some`, otherwise all kits with `default == true`.
/// - Fills missing `exclusive` groups with the group's first `default` kit, or its first kit.
/// - Applies `conflicts` in registry order, dropping conflicted ids and recording them in `drop`.
/// - Keeps required kits not in `drop`, plus picked kits (skipping `problem` kits unless `explicit` is set).
pub fn select_cli<'a>(
    kits: &'a [Kit],
    explicit: Option<&[String]>,
    installed: Option<&[String]>,
) -> Vec<&'a Kit> {
    let mut pick = initial_cli_picks(kits, explicit, installed);
    fill_exclusive_defaults(kits, &mut pick);

    let mut drop: BTreeSet<&str> = BTreeSet::new();
    for kit in kits {
        if pick.contains(&kit.id) {
            for conflict in &kit.conflicts {
                pick.remove(conflict);
                drop.insert(conflict.as_str());
            }
        }
    }

    let is_explicit = explicit.is_some();
    kits.iter()
        .filter(|kit| {
            (kit.required && !drop.contains(kit.id.as_str()))
                || (pick.contains(&kit.id) && (is_explicit || kit.problem.is_none()))
        })
        .collect()
}

fn initial_cli_picks(
    kits: &[Kit],
    explicit: Option<&[String]>,
    installed: Option<&[String]>,
) -> BTreeSet<String> {
    match explicit {
        Some(list) => {
            let mut set = BTreeSet::new();
            if list.iter().any(|id| id == "all") {
                for kit in kits.iter().filter(|k| k.exclusive.is_none()) {
                    set.insert(kit.id.clone());
                }
            }
            set.extend(list.iter().cloned());
            set
        }
        None => match installed {
            Some(ids) => ids.iter().cloned().collect(),
            None => kits
                .iter()
                .filter(|k| k.default)
                .map(|k| k.id.clone())
                .collect(),
        },
    }
}

fn fill_exclusive_defaults(kits: &[Kit], pick: &mut BTreeSet<String>) {
    for group in exclusive_groups(kits) {
        let mut members = kits
            .iter()
            .filter(|k| k.exclusive.as_deref() == Some(group));
        if !members.clone().any(|k| pick.contains(&k.id))
            && let Some(chosen) = members
                .clone()
                .find(|k| k.default)
                .or_else(|| members.next())
        {
            pick.insert(chosen.id.clone());
        }
    }
}

/// GUI fresh selection when no valid kits are installed (`freshSelection191`).
/// Picks the first non-problem kit whose id is `"vanilla"` or ends with `"-vanilla"` per exclusive group.
pub fn select_fresh(kits: &[Kit]) -> Vec<&Kit> {
    let mut pick: BTreeSet<&str> = BTreeSet::new();
    for group in exclusive_groups(kits) {
        let candidate = kits.iter().find(|k| {
            k.exclusive.as_deref() == Some(group)
                && k.problem.is_none()
                && (k.id == "vanilla" || k.id.ends_with("-vanilla"))
        });
        if let Some(kit) = candidate {
            pick.insert(kit.id.as_str());
        }
    }
    kits.iter()
        .filter(|k| pick.contains(k.id.as_str()))
        .collect()
}

/// GUI initial selection matching `Ce`:
/// migrates `installed` via `replaces`, filters to existing registry kits, and runs `select_cli`
/// (excluding auto-added `required` kits not in `installed`) or falls back to `select_fresh`.
pub fn select_gui<'a>(kits: &'a [Kit], installed: &[String]) -> Vec<&'a Kit> {
    let migrated = migrate_replaces(kits, installed);
    let existing: Vec<String> = migrated
        .into_iter()
        .filter(|id| kits.iter().any(|k| k.id == *id))
        .collect();
    if existing.is_empty() {
        return select_fresh(kits);
    }
    select_cli(kits, None, Some(&existing))
        .into_iter()
        .filter(|k| !k.required || existing.iter().any(|id| id == &k.id))
        .collect()
}

fn exclusive_groups(kits: &[Kit]) -> Vec<&str> {
    let mut groups = Vec::new();
    for kit in kits {
        if let Some(group) = kit.exclusive.as_deref()
            && !groups.contains(&group)
        {
            groups.push(group);
        }
    }
    groups
}
