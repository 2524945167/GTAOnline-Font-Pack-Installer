//! What the vehicle and weapon editors share: rewriting numbers in a game table, in update.rpf or in
//! the DLC originals a kit carries.

use std::{collections::BTreeSet, ops::Range, path::Path};

use engine::{
    kit::{StatEdit, StatEdits, StatField},
    ops::{Ctx, Error, Result, tree_files},
};
use rage::{text, weapons};

use crate::support::edit_text;

const MOUNTS: &str = "update.rpf/common/data/extratitleupdatedata.meta";

/// Where the tables of one editor live.
pub struct Tables<'a> {
    pub op: &'a str,
    pub wanted: fn(&str) -> bool,
    /// Kit directory with the originals of DLC tables update.rpf does not have.
    pub dlc: Option<&'a Path>,
    /// DLC pack and path inside that pack for a file of that directory.
    pub place: fn(&str) -> (&str, String),
}

/// A table's new text, or `None` when it holds nothing that changes. Adds what it found to the set.
type Rewrite = fn(&str, &StatEdits, &mut BTreeSet<String>) -> Result<Option<String>>;

impl Tables<'_> {
    pub fn apply(&self, cx: &mut Ctx<'_, '_>, edits: &StatEdits, rewrite: Rewrite) -> Result<()> {
        let mut found = BTreeSet::new();
        self.each(cx, |content| rewrite(content, edits, &mut found))?;
        let missing: Vec<_> = edits
            .keys()
            .filter(|name| !found.contains(*name))
            .map(String::as_str)
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(Error::Invalid(format!(
            "{}：游戏数据里没有 {}",
            self.op,
            missing.join("、")
        )))
    }

    /// Hands every table to `rewrite` and stores the texts it returns.
    pub fn each(
        &self,
        cx: &mut Ctx<'_, '_>,
        mut rewrite: impl FnMut(&str) -> Result<Option<String>>,
    ) -> Result<()> {
        let tables: BTreeSet<String> = cx
            .list_paths("update.rpf", "update.rpf/")
            .into_iter()
            .filter(|path| (self.wanted)(path))
            .collect();
        for path in &tables {
            let content = text::latin1(&cx.read(path)?);
            if let Some(updated) = rewrite(&content)? {
                cx.edit(path, text::encode_latin1(&updated))?;
            }
        }
        let originals = self.dlc.map(|dir| tree_files(dir, &[])).transpose()?;
        for (name, file) in originals.unwrap_or_default() {
            let (pack, inside) = (self.place)(&name);
            let path = format!("update.rpf/dlc_patch/{pack}{inside}");
            if tables.contains(&path) {
                continue;
            }
            let content = text::latin1(&cx.kit_file(&file)?);
            if let Some(updated) = rewrite(&content)? {
                cx.stage(&path, text::encode_latin1(&updated))?;
                mount(cx, pack)?;
            }
        }
        Ok(())
    }
}

/// The edited value as the game data writes it; `None` when `raw` is no number.
pub fn changed(field: &StatField, edit: StatEdit, raw: &str) -> Option<String> {
    let value = field.shown(field.apply(edit, field.shown(weapons::parse(raw)?)));
    Some(match raw {
        "true" | "false" => (value != 0.0).to_string(),
        _ if field.whole => format!("{value:.0}"),
        _ => format!("{value:.9}"),
    })
}

/// Puts the new texts in place; `None` when there are none.
pub fn splice(content: &str, mut changes: Vec<(Range<usize>, String)>) -> Option<String> {
    if changes.is_empty() {
        return None;
    }
    changes.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(content.len() + changes.len() * 4);
    let mut at = 0;
    for (range, text) in changes {
        out.push_str(&content[at..range.start]);
        out.push_str(&text);
        at = range.end;
    }
    out.push_str(&content[at..]);
    Some(out)
}

/// The game only reads `dlc_patch/<pack>` once the pack is listed in the mount table.
fn mount(cx: &mut Ctx<'_, '_>, pack: &str) -> Result<()> {
    edit_text(cx, MOUNTS, |content| {
        if content
            .to_ascii_lowercase()
            .contains(&format!("/dlc_patch/{}/", pack.to_ascii_lowercase()))
        {
            return Ok(());
        }
        let at = content
            .rfind("</Mounts>")
            .ok_or_else(|| Error::Invalid(format!("{MOUNTS} 缺少 Mounts")))?;
        let item = format!(
            "\t<Item type=\"SExtraTitleUpdateMount\">\r\n\t\t\t<deviceName>dlc_{pack}:/</deviceName>\r\n\t\t\t<path>update:/dlc_patch/{pack}/</path>\r\n\t\t</Item>\r\n\t"
        );
        content.insert_str(at, &item);
        Ok(())
    })
}
