use std::collections::BTreeSet;

use super::{Action, Error, IF, JUMP, actions, word};

#[derive(Debug)]
pub struct Edit {
    pub offset: usize,
    pub delete: usize,
    pub insert: Vec<u8>,
}

pub fn relocate(bytes: &[u8], edits: &[Edit]) -> Result<Vec<u8>, Error> {
    let list = actions(bytes)?;
    let boundaries: BTreeSet<_> = list
        .iter()
        .map(|action| action.offset)
        .chain([bytes.len()])
        .collect();
    let mut edits: Vec<_> = edits.iter().collect();
    edits.sort_by_key(|edit| edit.offset);
    let mut end = 0;
    for edit in &edits {
        if edit.offset < end || !boundaries.contains(&edit.offset) {
            return Err(Error::Format("编辑重叠或起点不是指令边界"));
        }
        end = edit.offset.checked_add(edit.delete).ok_or(Error::Limit)?;
        if !boundaries.contains(&end) {
            return Err(Error::Format("编辑终点不是指令边界"));
        }
        actions(&edit.insert)?;
    }
    let mut output = Vec::new();
    let mut next = edits.iter().copied().peekable();
    let mut skip = 0;
    for action in list {
        while next.peek().is_some_and(|edit| edit.offset == action.offset) {
            let Some(edit) = next.next() else { break };
            output.extend(&edit.insert);
            skip = action.offset + edit.delete;
        }
        if action.offset >= skip {
            output.extend(remap(bytes, action, &edits, &boundaries)?);
        }
    }
    for edit in next {
        output.extend(&edit.insert);
    }
    validate_targets(&output)?;
    Ok(output)
}

fn validate_targets(bytes: &[u8]) -> Result<(), Error> {
    let list = actions(bytes)?;
    let bounds: BTreeSet<_> = list
        .iter()
        .map(|action| action.offset)
        .chain([bytes.len()])
        .collect();
    for action in list {
        if matches!(action.opcode, JUMP | IF) {
            target(&action, &bounds)?;
        }
    }
    Ok(())
}

fn target(action: &Action<'_>, bounds: &BTreeSet<usize>) -> Result<usize, Error> {
    let delta = word(action.body, 0)? as i16;
    let to = action.end as i64 + i64::from(delta);
    usize::try_from(to)
        .ok()
        .filter(|pos| bounds.contains(pos))
        .ok_or(Error::Target(to))
}

fn remap(
    bytes: &[u8],
    action: Action<'_>,
    edits: &[&Edit],
    bounds: &BTreeSet<usize>,
) -> Result<Vec<u8>, Error> {
    let shift = |pos: usize, header: bool| -> i64 {
        pos as i64
            + edits
                .iter()
                .filter(|edit| {
                    edit.offset < pos || header && edit.offset == pos && edit.delete == 0
                })
                .map(|edit| edit.insert.len() as i64 - edit.delete as i64)
                .sum::<i64>()
    };
    let mut raw = bytes[action.offset..action.end].to_vec();
    if matches!(action.opcode, JUMP | IF) {
        let dest = target(&action, bounds)?;
        if edits
            .iter()
            .any(|edit| edit.offset < dest && dest < edit.offset + edit.delete)
        {
            return Err(Error::Target(dest as i64));
        }
        let endpoint = shift(action.offset, true) + raw.len() as i64;
        let delta = i16::try_from(shift(dest, false) - endpoint).map_err(|_| Error::Limit)?;
        raw[3..5].copy_from_slice(&delta.to_le_bytes());
    }
    let offsets: &[usize] = match action.opcode {
        0x9b | 0x8e => &[action
            .body
            .len()
            .checked_sub(2)
            .ok_or(Error::Truncated(action.offset))?],
        0x94 => &[0],
        0x8f => &[1, 3, 5],
        _ => &[],
    };
    let mut begin = action.end;
    for &field in offsets {
        let size = usize::from(word(action.body, field)?);
        let end = begin.checked_add(size).ok_or(Error::Limit)?;
        if !bounds.contains(&end) {
            return Err(Error::Target(end as i64));
        }
        let new =
            u16::try_from(shift(end, false) - shift(begin, false)).map_err(|_| Error::Limit)?;
        raw[3 + field..5 + field].copy_from_slice(&new.to_le_bytes());
        begin = end;
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avm1::{POOL, constant_pool, encode_pool};

    #[test]
    fn relocates_branch_and_rejects_invalid_targets() {
        let original = [JUMP, 2, 0, 1, 0, 0x17, 0];
        let result = relocate(
            &original,
            &[Edit {
                offset: 5,
                delete: 1,
                insert: vec![0x17, 0x17],
            }],
        )
        .unwrap();
        assert_eq!(&result[..5], &[JUMP, 2, 0, 2, 0]);
        assert!(matches!(
            relocate(&[JUMP, 2, 0, 9, 0, 0], &[]),
            Err(Error::Target(_))
        ));
        assert!(actions(&[POOL, 4, 0, 1]).is_err());
        let pool = encode_pool(&["汉", "two"]).unwrap();
        assert_eq!(
            constant_pool(&pool[3..]).unwrap(),
            ["汉".as_bytes(), b"two"]
        );
    }

    #[test]
    fn relocates_function_span() {
        let bytes = [0x9b, 5, 0, 0, 0, 0, 1, 0, 0x17, 0];
        let output = relocate(
            &bytes,
            &[Edit {
                offset: 8,
                delete: 1,
                insert: vec![0x17, 0x17],
            }],
        )
        .unwrap();
        assert_eq!(&output[6..8], &[2, 0]);
    }
}
