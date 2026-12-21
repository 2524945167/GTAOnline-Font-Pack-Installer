//! Locates numbers inside `handling.meta`, the per-vehicle physics table.
//!
//! Field ids are the XML tag, plus `.x`/`.y`/`.z` for a vector. Values that live in a
//! `SubHandlingData` item carry the prefix of that item, for example `fly.fThrust`.

use std::ops::Range;

/// Field prefix, sub item type and, where one vehicle has several such items, its `handlingType`.
const SECTIONS: [(&str, &str, &str); 7] = [
    ("car", "CCarHandlingData", ""),
    ("fly", "CFlyingHandlingData", "HANDLING_TYPE_FLYING"),
    (
        "hover",
        "CFlyingHandlingData",
        "HANDLING_TYPE_VERTICAL_FLYING",
    ),
    ("special", "CSpecialFlightHandlingData", ""),
    ("bike", "CBikeHandlingData", ""),
    ("boat", "CBoatHandlingData", ""),
    ("sub", "CSubmarineHandlingData", ""),
];

/// Every vehicle in the table: its upper-case handling name and the text that belongs to it.
pub fn entries(content: &str) -> Vec<(String, Range<usize>)> {
    const OPEN: &str = "<handlingName>";
    let starts: Vec<usize> = content.match_indices(OPEN).map(|(at, _)| at).collect();
    starts
        .iter()
        .enumerate()
        .filter_map(|(i, &start)| {
            let end = starts.get(i + 1).copied().unwrap_or(content.len());
            let body = start + OPEN.len();
            let name = content[body..end].split('<').next()?.trim();
            Some((name.to_ascii_uppercase(), body..end))
        })
        .collect()
}

/// Where the number of `field` is written inside one vehicle's text; empty when it has no such field.
pub fn locate(content: &str, entry: Range<usize>, field: &str) -> Vec<Range<usize>> {
    let (places, tag) = holders(content, entry, field);
    places
        .into_iter()
        .filter_map(|place| number(content, place, tag))
        .collect()
}

/// Where a `field` the vehicle's text leaves out can be added; `None` without the sub item it belongs to.
pub fn gap(content: &str, entry: Range<usize>, field: &str) -> Option<usize> {
    let (places, _) = holders(content, entry, field);
    let end = places.first()?.end;
    content[end..].starts_with('<').then_some(end)
}

/// The stretches of text that may hold `field`, and its name there.
fn holders<'a>(content: &str, entry: Range<usize>, field: &'a str) -> (Vec<Range<usize>>, &'a str) {
    let block = &content[entry.clone()];
    let section = field
        .split_once('.')
        .and_then(|(prefix, rest)| Some((SECTIONS.iter().find(|s| s.0 == prefix)?, rest)));
    let Some((&(_, kind, handling_type), rest)) = section else {
        let end = block.find("<SubHandlingData").unwrap_or(block.len());
        let own = entry.start..entry.start + end;
        return (vec![own], field);
    };
    let items = block
        .match_indices(&format!("<Item type=\"{kind}\">"))
        .filter_map(|(at, _)| {
            let item = &block[at..at + block[at..].find("</Item>")?];
            let wanted = handling_type.is_empty()
                || item.contains(&format!("<handlingType>{handling_type}<"));
            let start = entry.start + at;
            wanted.then_some(start..start + item.len())
        })
        .collect();
    (items, rest)
}

/// Parses a value as the game data writes it, including the odd `-30.0f`.
pub fn parse(raw: &str) -> Option<f64> {
    raw.trim().trim_end_matches(['f', 'F']).parse().ok()
}

/// Where the `value` (or the named axis) of a tag is written.
pub(crate) fn number(content: &str, within: Range<usize>, field: &str) -> Option<Range<usize>> {
    let (tag, axis) = field.split_once('.').unwrap_or((field, "value"));
    let open = format!("<{tag}");
    let text = &content[within.clone()];
    let start = text
        .match_indices(&open)
        .map(|(at, _)| at + open.len())
        .find(|&at| text[at..].starts_with(char::is_whitespace))?;
    let attributes = &text[start..start + text[start..].find('>')?];
    attributes.match_indices(axis).find_map(|(at, _)| {
        let after = attributes[at + axis.len()..].trim_start();
        let quoted = after.strip_prefix('=')?.trim_start().strip_prefix('"')?;
        if !attributes[..at].ends_with(char::is_whitespace) {
            return None;
        }
        let begin = within.start + start + attributes.len() - quoted.len();
        Some(begin..begin + quoted.find('"')?)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{entries, gap, locate, parse};

    const TABLE: &str = r#"<HandlingData><Item type="CHandlingData"><handlingName>hydra</handlingName>
<fMass value="1400.0"/><vecCentreOfMassOffset x="0.1" y = "-0.2" z="-30.0f" />
<SubHandlingData>
<Item type="CFlyingHandlingData"><fThrust value="0.8"/><vecTurnRes x="1" y="2" z="3"/><handlingType>HANDLING_TYPE_FLYING</handlingType></Item>
<Item type="CFlyingHandlingData"><fThrust value="1.5"/><handlingType>HANDLING_TYPE_VERTICAL_FLYING</handlingType></Item>
</SubHandlingData></Item>
<Item type="CHandlingData"><handlingName>BATI</handlingName><fMassX value="1"/><fMass value="200"/></Item></HandlingData>"#;

    #[test]
    fn finds_each_kind_of_field() {
        let rows = entries(TABLE);
        assert_eq!(rows[0].0, "HYDRA");
        let read = |row: usize, field| -> Vec<f64> {
            locate(TABLE, rows[row].1.clone(), field)
                .into_iter()
                .map(|range| parse(&TABLE[range]).unwrap())
                .collect()
        };
        assert_eq!(read(0, "fMass"), [1400.0]);
        assert_eq!(read(0, "vecCentreOfMassOffset.y"), [-0.2]);
        assert_eq!(read(0, "vecCentreOfMassOffset.z"), [-30.0]);
        assert_eq!(read(0, "fly.fThrust"), [0.8]);
        assert_eq!(read(0, "fly.vecTurnRes.z"), [3.0]);
        assert_eq!(read(0, "hover.fThrust"), [1.5]);
        assert_eq!(read(1, "fMass"), [200.0]);
        assert!(read(1, "fly.fThrust").is_empty());
        assert!(read(0, "fThrust").is_empty());
        let at = gap(TABLE, rows[0].1.clone(), "fly.fMoveRes").unwrap();
        assert!(
            TABLE[at..]
                .starts_with("</Item>\n<Item type=\"CFlyingHandlingData\"><fThrust value=\"1.5\"")
        );
        assert!(gap(TABLE, rows[0].1.clone(), "car.fJumpForceScale").is_none());
        assert!(gap(TABLE, rows[1].1.clone(), "fDriveForce").is_none());
    }
}
