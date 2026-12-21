use std::{fmt::Write as _, path::Path};

use rage::{
    pso::Pso,
    rpf::{EntryKind, EntryRef},
};

use crate::{Result, invalid, keys::KeySource};

pub fn inspect(keys: &KeySource, path: &Path, entry: Option<&str>) -> Result<String> {
    let archive = super::open(path, keys)?;
    let mut report = format!(
        "{} {:?}\n",
        archive.root().name(),
        archive.root().encryption()
    );
    if let Some(path) = entry {
        let item = archive
            .find(path)
            .ok_or_else(|| invalid(format!("条目不存在：{path}")))?;
        if !matches!(item.entry().kind(), EntryKind::Directory { .. }) && item.nested().is_none() {
            let data = item.read()?;
            if data.starts_with(b"PSIN") {
                return describe_pso(&data);
            }
        }
        describe(item, &mut report);
        let prefix = format!("{}/", item.entry().path());
        for child in archive
            .entries()
            .filter(|e| e.entry().path().starts_with(&prefix))
        {
            describe(child, &mut report);
        }
    } else {
        for item in archive.entries() {
            describe(item, &mut report);
        }
    }
    Ok(report)
}

fn describe(item: EntryRef<'_>, out: &mut String) {
    let entry = item.entry();
    let _ = writeln!(
        out,
        "{}  {} B  {:?}  TOC {:?}{}",
        entry.path(),
        entry.stored_len(),
        entry.kind(),
        item.owner().encryption(),
        item.nested()
            .map_or_else(String::new, |node| format!(" → {:?}", node.encryption()))
    );
}

fn describe_pso(data: &[u8]) -> Result<String> {
    let pso = Pso::parse(data)?;
    let mut sections: Vec<_> = pso.sections().values().collect();
    sections.sort_by_key(|s| s.offset);
    let sections = sections
        .iter()
        .map(|s| format!("{}@{}+{}", String::from_utf8_lossy(&s.tag), s.offset, s.len))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = format!(
        "sections {sections} | blocks {} | structs {}\nPMAP root {}\n",
        pso.blocks().len(),
        pso.structs().len(),
        pso.root_block()
    );
    for block in pso.blocks() {
        let _ = writeln!(
            out,
            "block {} {:#x} @{}+{}",
            block.id, block.name_hash, block.offset, block.len
        );
    }
    for structure in pso.structs().values() {
        let blocks: Vec<_> = pso
            .blocks()
            .iter()
            .filter(|b| b.name_hash == structure.name_hash)
            .collect();
        let bytes: u64 = blocks.iter().map(|b| u64::from(b.len)).sum();
        let items = bytes as f64 / f64::from(structure.size);
        let _ = writeln!(
            out,
            "struct {:#x} size {}, {} members, data blocks {}, items {}",
            structure.name_hash,
            structure.size,
            structure.members.len(),
            blocks.len(),
            items
        );
        for member in &structure.members {
            let _ = writeln!(
                out,
                "   {:#x} type {} sub {} off {} ref {:#x}",
                member.name_hash,
                member.field_type,
                member.sub_type,
                member.offset,
                member.ref_hash
            );
        }
    }
    Ok(out)
}
