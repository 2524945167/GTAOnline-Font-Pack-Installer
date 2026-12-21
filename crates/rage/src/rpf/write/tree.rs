use std::collections::{BTreeMap, BTreeSet};

use super::{Archive, Change, Error, NewEntry};
use crate::rpf::{ArchiveNode, EntryKind, parse::join};

pub(super) struct Item<'a> {
    pub(super) name: String,
    pub(super) local: String,
    pub(super) old: Option<usize>,
    pub(super) change: Option<&'a Change>,
    pub(super) children: Option<(u32, u32)>,
    pub(super) last: bool,
}

pub(super) fn order<'a>(
    node: &ArchiveNode,
    changes: &BTreeMap<String, &'a Change>,
    last: &BTreeSet<String>,
) -> Result<Vec<Item<'a>>, Error> {
    let mut table = BTreeMap::new();
    for (index, entry) in node.entries.iter().enumerate().skip(1) {
        table.insert(
            entry.local.clone(),
            Item {
                name: entry.name.clone(),
                local: entry.local.clone(),
                old: Some(index),
                change: None,
                children: entry.is_dir().then_some((0, 0)),
                last: false,
            },
        );
    }
    for (path, &change) in changes {
        insert_change(&mut table, path, change)?;
    }
    for path in last {
        let item = table
            .get_mut(path)
            .filter(|item| item.children.is_none())
            .ok_or_else(|| Error::Missing(join(&node.path, path)))?;
        item.last = true;
    }
    let mut children = BTreeMap::<String, Vec<Item<'_>>>::new();
    for (path, item) in table {
        let parent = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        children.entry(parent.into()).or_default().push(item);
    }
    for siblings in children.values_mut() {
        siblings.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    }
    flatten(children)
}

fn flatten(mut children: BTreeMap<String, Vec<Item<'_>>>) -> Result<Vec<Item<'_>>, Error> {
    let mut order = vec![Item {
        name: String::new(),
        local: String::new(),
        old: None,
        change: None,
        children: Some((0, 0)),
        last: false,
    }];
    let mut pending = vec![0usize];
    while let Some(index) = pending.pop() {
        let first = u32::try_from(order.len()).map_err(|_| Error::Limit("TOC 条目数".into()))?;
        let Some(items) = children.remove(&order[index].local) else {
            order[index].children = Some((first, 0));
            continue;
        };
        let count = u32::try_from(items.len()).map_err(|_| Error::Limit("TOC 条目数".into()))?;
        order[index].children = Some((first, count));
        pending.extend(
            items
                .iter()
                .enumerate()
                .rev()
                .filter_map(|(i, item)| item.children.map(|_| order.len() + i)),
        );
        order.extend(items);
    }
    if !children.is_empty() {
        return Err(Error::Format("变更路径含非目录祖先".into()));
    }
    Ok(order)
}

fn insert_change<'a>(
    table: &mut BTreeMap<String, Item<'a>>,
    path: &str,
    change: &'a Change,
) -> Result<(), Error> {
    let name = match change {
        Change::Put(NewEntry::Stored(entry)) => entry.name.as_str(),
        _ => basename(path),
    };
    if let Some(item) = table.get_mut(path) {
        if item.children.is_some() {
            return Err(Error::Format(format!("变更指向目录：{path}")));
        }
        if matches!(change, Change::Put(NewEntry::Stored(_))) {
            item.name = name.into();
        }
        item.change = Some(change);
        return Ok(());
    }
    if matches!(change, Change::Edit(_)) {
        return Err(Error::Missing(path.into()));
    }
    let item = Item {
        name: name.into(),
        local: path.into(),
        old: None,
        change: Some(change),
        children: None,
        last: false,
    };
    table.insert(path.into(), item);
    for (index, _) in path.match_indices('/') {
        let parent = &path[..index];
        let item = table.entry(parent.into()).or_insert_with(|| Item {
            name: basename(parent).into(),
            local: parent.into(),
            old: None,
            change: None,
            children: Some((0, 0)),
            last: false,
        });
        if item.children.is_none() {
            return Err(Error::Format(format!("变更的祖先不是目录：{parent}")));
        }
    }
    Ok(())
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(super) fn route(archive: &Archive, path: &str) -> (usize, String) {
    for (index, _) in path.match_indices('/').rev() {
        if let Some(&(owner, entry)) = archive.index.get(&path[..index])
            && let Some(&node) = archive.nodes[owner].children.get(&entry)
        {
            return (node, path[index + 1..].into());
        }
    }
    (0, path.into())
}

pub(super) fn original_kind(node: &ArchiveNode, item: &Item<'_>) -> Option<EntryKind> {
    item.old.map(|old| node.entries[old].kind)
}
