use std::collections::{BTreeMap, BTreeSet};

use engine::ops::Result;
use rage::{
    avm1::{self, Action, Edit},
    gfx::{Movie, Tag},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{Translation, invalid};

type Pending = BTreeMap<(Option<u16>, usize), Vec<Request>>;
type Reviews = Vec<(String, Vec<Review>)>;

#[derive(Deserialize)]
#[serde(untagged)]
enum Slot {
    Exact(usize),
    Range([usize; 2]),
}

impl Slot {
    fn contains(&self, index: usize) -> bool {
        match self {
            Self::Exact(value) => *value == index,
            Self::Range([min, max]) => (*min..=*max).contains(&index),
        }
    }
}

#[derive(Deserialize)]
struct Review {
    action: String,
    fields: Vec<u16>,
    slots: Vec<Slot>,
}

struct Request {
    key: String,
    mode: u8,
    action: usize,
    slot: usize,
    text: String,
}

pub(super) fn translate(
    movie: &mut Movie,
    name: &str,
    requests: Vec<(String, Translation)>,
) -> Result<BTreeSet<u16>> {
    let mut fields = BTreeSet::new();
    if requests.is_empty() {
        return Ok(fields);
    }
    let pending = parse_requests(requests)?;
    let reviews: Reviews = serde_json::from_str(include_str!("reviewed.json"))
        .map_err(|error| invalid(&format!("AS2 审核表格式有误：{error}")))?;
    let mut state = BlockEditor {
        pending,
        name,
        reviews,
        fields: &mut fields,
    };
    let mut offset = movie.header_len();
    for tag in &mut movie.tags {
        let start = offset + tag.header_len();
        offset = start + tag.body.len();
        state.tag(tag, start, None, 0)?;
    }
    if !state.pending.is_empty() {
        let items: Vec<_> = state
            .pending
            .values()
            .flatten()
            .map(|request| request.key.as_str())
            .collect();
        return Err(invalid(&format!("{name} 缺少 AS2 定位 {items:?}")));
    }
    Ok(fields)
}

fn parse_requests(requests: Vec<(String, Translation)>) -> Result<Pending> {
    let mut pending = Pending::new();
    for (key, entry) in requests {
        let mut parts = key.split(':');
        let invalid_key = || invalid(&format!("{key}: 无效的 AS2 定位或译文"));
        if parts.next() != Some("AS2") {
            return Err(invalid_key());
        }
        let owner = match parts.next() {
            Some("root") => None,
            Some(id) => Some(id.parse().map_err(|_| invalid_key())?),
            None => return Err(invalid_key()),
        };
        let offset = parts
            .next()
            .and_then(|part| part.parse().ok())
            .ok_or_else(invalid_key)?;
        let selector = parts.next().ok_or_else(invalid_key)?;
        let (mode, action) = if let Some(action) = selector.strip_prefix("pool") {
            (avm1::POOL, action)
        } else if let Some(action) = selector.strip_prefix("push") {
            (avm1::PUSH, action)
        } else {
            return Err(invalid_key());
        };
        let action = action.parse().map_err(|_| invalid_key())?;
        let slot = parts
            .next()
            .and_then(|part| part.parse().ok())
            .ok_or_else(invalid_key)?;
        if parts.next().is_some() || entry.zh.len() != 1 {
            return Err(invalid_key());
        }
        let [text]: [String; 1] = entry.zh.try_into().map_err(|_| invalid_key())?;
        pending.entry((owner, offset)).or_default().push(Request {
            key,
            mode,
            action,
            slot,
            text,
        });
    }
    Ok(pending)
}

struct BlockEditor<'a> {
    pending: Pending,
    name: &'a str,
    reviews: Reviews,
    fields: &'a mut BTreeSet<u16>,
}

impl BlockEditor<'_> {
    fn tag(
        &mut self,
        tag: &mut Tag,
        position: usize,
        owner: Option<u16>,
        depth: usize,
    ) -> Result<bool> {
        if self.pending.is_empty() {
            return Ok(false);
        }
        if depth >= 128 {
            return Err(invalid("AS2 Sprite 层级过深"));
        }
        match tag.code {
            12 | 59 => {
                let prefix = if tag.code == 59 { 2 } else { 0 };
                let owner = if prefix == 2 {
                    tag.character_id()
                } else {
                    owner
                };
                if let Some(requests) = self.pending.remove(&(owner, position)) {
                    let bytes = tag
                        .body
                        .get(prefix..)
                        .ok_or_else(|| invalid("AS2 脚本截断"))?;
                    let updated = self.block(bytes, requests)?;
                    tag.body.truncate(prefix);
                    tag.body.extend(updated);
                    tag.long = true;
                    return Ok(true);
                }
            }
            39 => return self.sprite(tag, position, depth),
            _ => {}
        }
        Ok(false)
    }

    fn sprite(&mut self, tag: &mut Tag, position: usize, depth: usize) -> Result<bool> {
        let (header, mut remainder) = tag
            .body
            .split_at_checked(4)
            .ok_or_else(|| invalid("DefineSprite 截断"))?;
        let mut offset = position + 4;
        let mut output = header.to_vec();
        let mut changed = false;
        while !remainder.is_empty() && !self.pending.is_empty() {
            let mut child = Tag::read(&mut remainder)?;
            let start = offset + child.header_len();
            offset = start + child.body.len();
            changed |= self.tag(&mut child, start, tag.character_id(), depth + 1)?;
            child.write(&mut output)?;
            if child.code == 0 {
                break;
            }
        }
        if changed {
            output.extend(remainder);
            tag.body = output;
            tag.long = true;
        }
        Ok(changed)
    }

    fn block(&mut self, bytes: &[u8], requests: Vec<Request>) -> Result<Vec<u8>> {
        let key = format!("{}:{:x}", self.name, Sha256::digest(bytes));
        let reviews = self
            .reviews
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, entries)| entries);
        let mut by_action = BTreeMap::<usize, Vec<Request>>::new();
        for request in requests {
            let mode = if request.mode == avm1::POOL {
                "pool"
            } else {
                "push"
            };
            let selector = format!("{mode}{}", request.action);
            let review = reviews
                .and_then(|items| {
                    items.iter().find(|item| {
                        item.action == selector
                            && item.slots.iter().any(|slot| slot.contains(request.slot))
                    })
                })
                .ok_or_else(|| {
                    invalid(&format!(
                        "{} 在此动作块中缺少已审核的纯显示用途",
                        request.key
                    ))
                })?;
            self.fields.extend(&review.fields);
            by_action.entry(request.action).or_default().push(request);
        }
        let mut edits = Vec::new();
        for action in avm1::actions(bytes)? {
            let Some(requests) = by_action.remove(&action.offset) else {
                continue;
            };
            edits.push(rewrite_action(action, requests)?);
        }
        if !by_action.is_empty() {
            return Err(invalid("AS2 动作偏移未对齐到指令边界"));
        }
        Ok(avm1::relocate(bytes, &edits)?)
    }
}

fn rewrite_action(action: Action<'_>, requests: Vec<Request>) -> Result<Edit> {
    let slots = avm1::string_slots(action)?;
    let mut changes = BTreeMap::new();
    for request in requests {
        let slot = slots
            .get(request.slot)
            .and_then(Clone::clone)
            .filter(|_| request.mode == action.opcode)
            .ok_or_else(|| invalid(&format!("{} 未指向 AS2 字符串", request.key)))?;
        changes.insert(slot.start, (slot.end, request.text));
    }
    let mut previous = 0;
    let mut body = Vec::new();
    for (start, (end, text)) in changes {
        body.extend(&action.body[previous..start]);
        body.extend(text.as_bytes());
        body.push(0);
        previous = end;
    }
    body.extend(&action.body[previous..]);
    Ok(Edit {
        offset: action.offset,
        delete: action.end - action.offset,
        insert: avm1::encode_action(action.opcode, &body)?,
    })
}
