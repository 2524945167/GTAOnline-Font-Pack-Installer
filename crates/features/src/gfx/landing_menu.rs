use std::collections::HashMap;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use serde::Deserialize;

use super::{read_u16, take};

pub(super) struct LandingMenu;

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct Config {
    /// 目标首页页面 ID。
    page: Option<String>,
    #[serde(default)]
    /// 菜单项 ID 的显示顺序。
    order: Vec<String>,
    #[serde(default)]
    /// 要隐藏的菜单项 ID。
    remove: Vec<String>,
    /// 原默认项被移除时采用的菜单项 ID。
    fallback: Option<String>,
}

impl Op for LandingMenu {
    const NAME: &'static str = "landingMenu";
    const SUMMARY: &'static str = "调整游戏首页菜单";
    const EXAMPLE: &'static str = r#"{"order":["LandingCatSp","LandingCatMp"],"remove":["LandingCatGtaPlus"],"fallback":"LandingCatSp"}"#;
    const PHASE: Phase = Phase::LandingMenu;
    type Config = Config;

    fn apply(config: &Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let path = "update.rpf/x64/data/ui/landing_page_deck.ymt";
        let bytes = cx.read(path)?;
        let mut input = bytes.strip_prefix(b"RBF0").ok_or_else(invalid)?;
        let (name, ty) = descriptor(&mut input, &mut Vec::new())?;
        if ty != 0 {
            return Err(invalid());
        }
        let mut descriptors = vec![name];
        let mut root = node(name, &mut input, &mut descriptors, 0)?;
        if !input.is_empty() {
            return Err(invalid());
        }
        let page = config.page.as_deref().unwrap_or("modeSelect");
        let cats = root
            .kids
            .iter_mut()
            .find(|n| n.name == b"PageMap")
            .and_then(|n| {
                n.kids
                    .iter_mut()
                    .find(|n| n.attribute(b"key") == Some(page.as_bytes()))
            })
            .and_then(|n| n.kids.iter_mut().find(|n| n.name == b"Categories"))
            .ok_or_else(|| Error::Invalid(format!("landingMenu: 页面 {page} 缺少分类")))?;
        for id in config
            .order
            .iter()
            .chain(&config.remove)
            .chain(&config.fallback)
        {
            if !id.is_empty() && !cats.kids.iter().any(|node| node.id() == id.as_bytes()) {
                return Err(Error::Invalid(format!("landingMenu: 未知分类 {id}")));
            }
        }
        cats.kids.retain(|node| !listed(&config.remove, node.id()));
        cats.kids.sort_by_key(|node| {
            config
                .order
                .iter()
                .position(|id| id.as_bytes() == node.id())
                .unwrap_or(config.order.len())
        });
        let fallback = config
            .fallback
            .as_deref()
            .map(str::as_bytes)
            .or_else(|| cats.kids.first().map(Node::id))
            .map(|id| [id, &[0]].concat());
        root.redirect(&config.remove, fallback.as_deref())?;
        let mut out = b"RBF0".to_vec();
        root.encode(&mut out, &mut HashMap::new())?;
        cx.edit(path, out)
    }
}

fn listed(list: &[String], id: &[u8]) -> bool {
    list.iter().any(|item| item.as_bytes() == id)
}

fn invalid() -> Error {
    Error::Invalid("landingMenu: RBF0 结构无效".into())
}

struct Node<'a> {
    name: &'a [u8],
    extra: &'a [u8],
    sequence: Vec<Part<'a>>,
    kids: Vec<Node<'a>>,
    bytes: Vec<u8>,
}

enum Part<'a> {
    Child,
    Bytes,
    Attr(&'a [u8], u8, &'a [u8]),
}

fn descriptor<'a>(input: &mut &'a [u8], descriptors: &mut Vec<&'a [u8]>) -> Result<(&'a [u8], u8)> {
    let head = take(input, 2)?;
    let id = usize::from(head[0]);
    if id >= 253 {
        return Err(invalid());
    }
    if id == descriptors.len() {
        let len = usize::from(read_u16(input)?);
        descriptors.push(take(input, len)?);
    }
    Ok((*descriptors.get(id).ok_or_else(invalid)?, head[1]))
}

fn node<'a>(
    name: &'a [u8],
    input: &mut &'a [u8],
    descriptors: &mut Vec<&'a [u8]>,
    depth: usize,
) -> Result<Node<'a>> {
    if depth >= 128 {
        return Err(invalid());
    }
    let extra = take(input, 6)?;
    let mut out = Node {
        name,
        extra,
        sequence: Vec::new(),
        kids: Vec::new(),
        bytes: Vec::new(),
    };
    loop {
        if input.starts_with(&[0xff, 0xff]) {
            take(input, 2)?;
            return Ok(out);
        }
        if input.starts_with(&[0xfd, 0xff]) {
            take(input, 2)?;
            let len: [u8; 4] = take(input, 4)?.try_into().map_err(|_| invalid())?;
            out.bytes = take(input, u32::from_le_bytes(len) as usize)?.into();
            out.sequence.push(Part::Bytes);
            continue;
        }
        let (name, ty) = descriptor(input, descriptors)?;
        if ty == 0 {
            out.kids.push(node(name, input, descriptors, depth + 1)?);
            out.sequence.push(Part::Child);
        } else {
            let len = match ty {
                0x10 | 0x40 => 4,
                0x20 | 0x30 => 0,
                0x50 => 12,
                0x60 => 2 + usize::from(read_u16(&mut &**input)?),
                _ => return Err(invalid()),
            };
            out.sequence.push(Part::Attr(name, ty, take(input, len)?));
        }
    }
}

impl<'a> Node<'a> {
    fn attribute(&self, key: &[u8]) -> Option<&[u8]> {
        self.sequence.iter().find_map(|part| match part {
            Part::Attr(name, 0x60, bytes) if *name == key => bytes.get(2..),
            _ => None,
        })
    }

    fn text(&self) -> &[u8] {
        let end = self
            .bytes
            .iter()
            .rposition(|&b| b != 0)
            .map_or(0, |i| i + 1);
        self.bytes[..end].trim_ascii()
    }

    fn id(&self) -> &[u8] {
        self.kids
            .iter()
            .find(|n| n.name == b"ID")
            .map_or(&[], Self::text)
    }

    fn redirect(&mut self, remove: &[String], fallback: Option<&[u8]>) -> Result<()> {
        if self.name == b"DefaultCategoryId" && listed(remove, self.text()) {
            self.bytes = fallback.ok_or_else(invalid)?.into();
        }
        for child in &mut self.kids {
            child.redirect(remove, fallback)?;
        }
        Ok(())
    }

    fn encode(&self, out: &mut Vec<u8>, ids: &mut HashMap<&'a [u8], u8>) -> Result<()> {
        write_tag(self.name, 0, out, ids)?;
        out.extend(self.extra);
        let mut kids = self.kids.iter();
        for part in &self.sequence {
            match part {
                Part::Child => {
                    if let Some(child) = kids.next() {
                        child.encode(out, ids)?;
                    }
                }
                Part::Bytes => {
                    out.extend([0xfd, 0xff]);
                    out.extend(
                        u32::try_from(self.bytes.len())
                            .map_err(|_| invalid())?
                            .to_le_bytes(),
                    );
                    out.extend(&self.bytes);
                }
                Part::Attr(name, ty, bytes) => {
                    write_tag(name, *ty, out, ids)?;
                    out.extend(*bytes);
                }
            }
        }
        for child in kids {
            child.encode(out, ids)?;
        }
        out.extend([0xff, 0xff]);
        Ok(())
    }
}

fn write_tag<'a>(
    name: &'a [u8],
    ty: u8,
    out: &mut Vec<u8>,
    ids: &mut HashMap<&'a [u8], u8>,
) -> Result<()> {
    if let Some(&id) = ids.get(name) {
        out.extend([id, ty]);
    } else {
        let id = u8::try_from(ids.len())
            .ok()
            .filter(|id| *id < 253)
            .ok_or_else(invalid)?;
        ids.insert(name, id);
        out.extend([id, ty]);
        out.extend(
            u16::try_from(name.len())
                .map_err(|_| invalid())?
                .to_le_bytes(),
        );
        out.extend(name);
    }
    Ok(())
}
