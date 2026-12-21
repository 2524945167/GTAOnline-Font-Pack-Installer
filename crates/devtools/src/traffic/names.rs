use std::{collections::HashMap, sync::LazyLock};

use icu_collator::{Collator, CollatorBorrowed};
use icu_locale_core::locale;
use rage::gxt2::Gxt2;
use regex::Regex;
use serde_json::{Map, Value};

use super::{assets::Assets, hash, text};
use crate::{Result, invalid};

const LANGS: [(&str, &str); 5] = [
    ("zh_CN", "chinesesimp"),
    ("zh_TW", "chinese"),
    ("en", "american"),
    ("jp", "japanese"),
    ("ko", "korean"),
];

pub struct Names([HashMap<u32, String>; 5]);

impl Names {
    pub fn catalog(assets: &Assets) -> Result<Self> {
        Self::load(assets, "global.gxt2", Order::Layers)
    }

    pub fn paint(assets: &Assets) -> Result<Self> {
        Self::load(assets, "global.gxt2", Order::Paths)
    }

    pub fn catalog_order(assets: &Assets) -> Result<Self> {
        Self::load(assets, "global.gxt2", Order::Legacy)
    }

    pub fn menu(assets: &Assets) -> Result<Self> {
        Self::load(assets, "mod_mnu.gxt2", Order::Menu)
    }

    fn load(assets: &Assets, filename: &str, order: Order) -> Result<Self> {
        let mounts = mounts(assets);
        let mut entries: Vec<_> = assets.named(filename).collect();
        match order {
            Order::Paths => {}
            Order::Legacy => entries.sort_by_key(|asset| asset.meta_rank()),
            Order::Layers => {
                let collation = english()?;
                entries.sort_by(|a, b| {
                    let key = |asset: &super::assets::Asset| {
                        let pack = asset
                            .pack("/dlcpacks/")
                            .or_else(|| asset.pack("/dlc_patch/"));
                        let layer = if asset.path.starts_with("update/update2.rpf/") {
                            3
                        } else if asset.path.starts_with("update/update.rpf/") {
                            2
                        } else {
                            u8::from(pack.is_some())
                        };
                        (layer, pack.and_then(|p| mounts.get(p)).copied())
                    };
                    key(a)
                        .cmp(&key(b))
                        .then_with(|| collation.compare(&a.path, &b.path))
                });
            }
            Order::Menu => entries.retain(|entry| entry.path.starts_with("update/update2.rpf/")),
        }
        let mut maps = std::array::from_fn(|_| HashMap::new());
        for entry in entries {
            let Some(i) = LANGS.iter().position(|(_, lang)| {
                entry.path.split('/').any(|part| {
                    part.strip_prefix(lang)
                        .is_some_and(|s| matches!(s, ".rpf" | "_rel.rpf" | "dlc.rpf"))
                })
            }) else {
                continue;
            };
            let gxt =
                Gxt2::parse(&entry.data).map_err(|e| invalid(format!("{}：{e}", entry.path)))?;
            for (key, value) in gxt.entries() {
                maps[i].insert(key, String::from_utf8_lossy(value).into_owned());
            }
        }
        Ok(Self(maps))
    }

    pub fn label(&self, key: &str) -> Option<Value> {
        if key.is_empty() || key.eq_ignore_ascii_case("null") {
            return None;
        }
        let key = hash(key);
        let get = |i: usize| {
            self.0[i]
                .get(&key)
                .map(|s| normalized(s))
                .filter(|s| !s.is_empty())
        };
        let english = get(2)?;
        Some(object(|i| {
            Value::String(get(i).unwrap_or_else(|| english.clone()))
        }))
    }

    pub fn english_label(&self, key: &str) -> Option<String> {
        self.0[2]
            .get(&hash(key))
            .map(|value| normalized(value))
            .filter(|value| !value.is_empty())
    }

    pub fn required(&self, key: u32) -> Result<Value> {
        let names = self.optional(key);
        if names.as_object().is_some_and(|map| {
            map.values()
                .all(|v| v.as_str().is_some_and(|s| !s.is_empty()))
        }) {
            Ok(names)
        } else {
            Err(invalid(format!("缺少五语游戏文本 0x{key:08x}：{names}")))
        }
    }

    pub fn optional(&self, key: u32) -> Value {
        object(|i| {
            self.0[i]
                .get(&key)
                .map_or(Value::Null, |s| Value::String(spaces(s)))
        })
    }
}

#[derive(Clone, Copy)]
enum Order {
    Layers,
    Legacy,
    Paths,
    Menu,
}

fn mounts(assets: &Assets) -> HashMap<String, usize> {
    let xml = [
        "update/update2.rpf/common/data/dlclist.xml",
        "update/update.rpf/common/data/dlclist.xml",
        "common.rpf/data/dlclist.xml",
    ]
    .iter()
    .find_map(|path| assets.named("dlclist.xml").find(|item| &item.path == path));
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<Item>\s*(?:platform:/dlcpacks/|dlcpacks:/)([^/<>]+)/?\s*</Item>")
            .unwrap_or_else(|_| unreachable!())
    });
    let mut result = HashMap::new();
    if let Some(xml) = xml {
        for capture in ENTRY.captures_iter(text(&xml.data)) {
            result.insert(capture[1].to_ascii_lowercase(), result.len());
        }
    }
    result
}

pub fn object(mut value: impl FnMut(usize) -> Value) -> Value {
    Value::Object(
        LANGS
            .iter()
            .enumerate()
            .map(|(i, (key, _))| ((*key).into(), value(i)))
            .collect::<Map<_, _>>(),
    )
}

pub fn spaces(value: &str) -> String {
    value.replace('µ', " ")
}

fn normalized(value: &str) -> String {
    static FORMAT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)~[a-z_0-9]*~").unwrap_or_else(|_| unreachable!()));
    FORMAT.replace_all(&spaces(value), "").trim().to_owned()
}

pub fn english() -> Result<CollatorBorrowed<'static>> {
    Collator::try_new(locale!("en").into(), Default::default())
        .map_err(|e| invalid(format!("无法加载英文排序规则：{e}")))
}
