//! AVM1 actions, constant pools and bytecode relocation.

mod relocate;

pub use relocate::{Edit, relocate};

pub const POOL: u8 = 0x88;
pub const PUSH: u8 = 0x96;
pub const JUMP: u8 = 0x99;
pub const IF: u8 = 0x9d;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("AVM1 数据截断，偏移 {0}")]
    Truncated(usize),
    #[error("AVM1 操作无效：{0}")]
    Format(&'static str),
    #[error("AVM1 长度或跳转超出格式范围")]
    Limit,
    #[error("AVM1 跳转目标不是有效指令边界：{0}")]
    Target(i64),
}

#[derive(Clone, Copy, Debug)]
pub struct Action<'a> {
    pub offset: usize,
    pub opcode: u8,
    pub body: &'a [u8],
    pub end: usize,
}

pub fn actions(bytes: &[u8]) -> Result<Vec<Action<'_>>, Error> {
    let mut list = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let opcode = bytes[offset];
        let (begin, length) = if opcode < 0x80 {
            (offset + 1, 0)
        } else {
            (offset + 3, usize::from(word(bytes, offset + 1)?))
        };
        let end = begin.checked_add(length).ok_or(Error::Limit)?;
        let body = bytes.get(begin..end).ok_or(Error::Truncated(offset))?;
        list.push(Action {
            offset,
            opcode,
            body,
            end,
        });
        offset = end;
    }
    Ok(list)
}

pub fn encode_action(opcode: u8, body: &[u8]) -> Result<Vec<u8>, Error> {
    let mut result = vec![opcode];
    if opcode >= 0x80 {
        let len = u16::try_from(body.len()).map_err(|_| Error::Limit)?;
        result.extend(len.to_le_bytes());
    } else if !body.is_empty() {
        return Err(Error::Format("短操作不能带数据"));
    }
    result.extend(body);
    Ok(result)
}

pub fn constant_pool(body: &[u8]) -> Result<Vec<&[u8]>, Error> {
    let count = usize::from(word(body, 0)?);
    let mut pos = 2;
    let mut values = Vec::new();
    for _ in 0..count {
        let end = string_end(body, pos)?;
        values.push(&body[pos..end - 1]);
        pos = end;
    }
    if body.len() != pos {
        return Err(Error::Format("常量池尾部有多余字节"));
    }
    Ok(values)
}

pub fn encode_pool<T: AsRef<[u8]>>(values: &[T]) -> Result<Vec<u8>, Error> {
    let count = u16::try_from(values.len()).map_err(|_| Error::Limit)?;
    let mut body = count.to_le_bytes().to_vec();
    for value in values {
        let value = value.as_ref();
        if value.contains(&0) {
            return Err(Error::Format("常量字符串包含 NUL"));
        }
        body.extend(value);
        body.push(0);
    }
    encode_action(POOL, &body)
}

pub fn string_slots(action: Action<'_>) -> Result<Vec<Option<std::ops::Range<usize>>>, Error> {
    let mut result = Vec::new();
    let body = action.body;
    if action.opcode == POOL {
        let mut start = 2;
        for value in constant_pool(body)? {
            let end = start + value.len() + 1;
            result.push(Some(start..end));
            start = end;
        }
    } else if action.opcode == PUSH {
        let mut pos = 0;
        while let Some(&kind) = body.get(pos) {
            pos += 1;
            if kind == 0 {
                let end = string_end(body, pos)?;
                result.push(Some(pos..end));
                pos = end;
            } else {
                let lengths = [0, 4, 0, 0, 1, 1, 8, 4, 1, 2];
                pos += lengths
                    .get(usize::from(kind))
                    .ok_or(Error::Format("未知 Push 类型"))?;
                if pos > body.len() {
                    return Err(Error::Truncated(pos));
                }
                result.push(None);
            }
        }
    } else {
        return Err(Error::Format("操作没有字符串槽"));
    }
    Ok(result)
}

fn word(bytes: &[u8], pos: usize) -> Result<u16, Error> {
    let slice = bytes
        .get(pos..pos.saturating_add(2))
        .ok_or(Error::Truncated(pos))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn string_end(body: &[u8], pos: usize) -> Result<usize, Error> {
    body.get(pos..)
        .and_then(|tail| tail.iter().position(|&x| x == 0))
        .map(|length| pos + length + 1)
        .ok_or(Error::Truncated(pos))
}
