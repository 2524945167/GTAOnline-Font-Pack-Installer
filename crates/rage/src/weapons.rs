//! Locates values inside the weapon tables (`weapons.meta`, `weaponcomponents.meta` and their DLC
//! counterparts).
//!
//! Field ids are the XML tag, plus `.x`/`.y`/`.z` for a vector. Tags are unique within an item.

use std::ops::Range;

use crate::handling;

/// Every weapon in the table: its name and the text that belongs to it.
pub fn entries(content: &str) -> Vec<(String, Range<usize>)> {
    items(content, "CWeaponInfo\"")
}

/// Every magazine a weapon can be fitted with.
pub fn magazines(content: &str) -> Vec<(String, Range<usize>)> {
    items(content, "CWeaponComponentClipInfo\"")
}

/// Every kind of ammunition, thrown weapons and rockets included.
pub fn ammo(content: &str) -> Vec<(String, Range<usize>)> {
    items(content, "CAmmo")
}

fn items(content: &str, kind: &str) -> Vec<(String, Range<usize>)> {
    content
        .match_indices(&format!("<Item type=\"{kind}"))
        .filter_map(|(at, _)| {
            let start = at + content[at..].find('>')? + 1;
            let entry = start..start + item_length(&content[start..]);
            Some((text(content, entry.clone(), "Name")?.to_owned(), entry))
        })
        .collect()
}

pub fn locate(content: &str, entry: Range<usize>, field: &str) -> Option<Range<usize>> {
    handling::number(content, entry, field)
}

/// The text between a tag's opening and closing.
pub fn text<'a>(content: &'a str, entry: Range<usize>, tag: &str) -> Option<&'a str> {
    let (_, rest) = content[entry].split_once(&format!("<{tag}>"))?;
    rest.split('<').next().map(str::trim)
}

/// Switches count as 1 and 0.
pub fn parse(raw: &str) -> Option<f64> {
    match raw {
        "true" => Some(1.0),
        "false" => Some(0.0),
        _ => handling::parse(raw),
    }
}

/// How far the item that just opened reaches, skipping the items inside it.
fn item_length(text: &str) -> usize {
    let mut depth = 1;
    for (at, _) in text.match_indices('<') {
        let tag = &text[at..];
        if tag.starts_with("</Item>") {
            depth -= 1;
            if depth == 0 {
                return at;
            }
        } else if tag.starts_with("<Item") {
            let closed = tag.find('>').is_some_and(|end| tag[..end].ends_with('/'));
            depth += usize::from(!closed);
        }
    }
    text.len()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{ammo, entries, locate, magazines, parse, text};

    #[test]
    fn keeps_weapons_apart() {
        let table = "<Item type=\"CWeaponInfo\"><Name>A</Name><Overrides><Item/><Item><X value=\"1\"/></Item></Overrides><On value=\"true\" /></Item><Item type=\"CWeaponInfo\"><Name>B</Name><Offset x=\"1\" y=\"2\" /></Item><Tail value=\"9\" />";
        let rows = entries(table);
        assert_eq!(rows.len(), 2);
        let (a, b) = (rows[0].1.clone(), rows[1].1.clone());
        assert_eq!(text(table, a.clone(), "Name"), Some("A"));
        assert_eq!(
            parse(&table[locate(table, a.clone(), "On").unwrap()]),
            Some(1.0)
        );
        assert_eq!(&table[locate(table, b.clone(), "Offset.y").unwrap()], "2");
        assert!(locate(table, a, "Offset.y").is_none() && locate(table, b, "Tail").is_none());
    }

    #[test]
    fn tells_item_kinds_apart() {
        let table = "<Item type=\"CAmmoInfo\"><Name>SHOT</Name></Item><Item type=\"CAmmoThrownInfo\"><Name>BALL</Name></Item><Item type=\"CWeaponComponentClipInfo\"><Name>CLIP</Name></Item><Item type=\"CWeaponComponentInfo\"><Name>GRIP</Name></Item>";
        let names = |rows: Vec<(String, _)>| rows.into_iter().map(|row| row.0).collect::<Vec<_>>();
        assert_eq!(names(ammo(table)), ["SHOT", "BALL"]);
        assert_eq!(names(magazines(table)), ["CLIP"]);
        assert!(entries(table).is_empty());
    }
}
