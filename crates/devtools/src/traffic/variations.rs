use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};

use rage::pso::Pso;
use regex::Regex;

use super::{
    assets::{Asset, Assets},
    binary,
    plates::STOCK_NAMES,
    text,
};
use crate::{Result, invalid};

#[derive(Default)]
pub struct Variation {
    pub colors: Vec<Vec<u8>>,
    pub plates: Vec<usize>,
}

#[derive(Default)]
pub struct Source<'a> {
    pub original: Option<&'a Asset>,
    pub patch: Option<&'a Asset>,
    pub variants: HashMap<String, Variation>,
}

pub struct Stock<'a> {
    pub base: HashMap<String, Variation>,
    pub sources: BTreeMap<&'a str, Source<'a>>,
    pub counts: HashMap<String, usize>,
}

impl<'a> Stock<'a> {
    pub fn read(assets: &'a Assets) -> Result<Self> {
        let base = base(assets.vanilla("carvariations.ymt")?)?;
        let mut counts = base
            .iter()
            .map(|(id, item)| (id.clone(), item.colors.len()))
            .collect::<HashMap<_, _>>();
        let mut sources = BTreeMap::<_, Source<'_>>::new();
        for asset in assets.ranked("carvariations.meta") {
            counts
                .extend(xml_items(asset).map(|(id, body)| (id, body.matches("<indices").count())));
            if let Some(pack) =
                standard_pack(asset, "/dlc_patch/", "common/data/carvariations.meta")
            {
                sources.entry(pack).or_default().patch = Some(asset);
            } else if let Some(pack) = standard_pack(
                asset,
                "/dlcpacks/",
                "dlc.rpf/common/data/carvariations.meta",
            ) {
                sources.entry(pack).or_default().original = Some(asset);
            }
        }
        for source in sources.values_mut() {
            if let Some(asset) = source.patch.or(source.original) {
                source.variants = xml_items(asset)
                    .map(|(id, body)| Ok((id, xml_variant(body)?)))
                    .collect::<Result<_>>()?;
            }
        }
        Ok(Self {
            base,
            sources,
            counts,
        })
    }
}

pub fn standard_pack<'a>(asset: &'a Asset, directory: &str, suffix: &str) -> Option<&'a str> {
    let (_, rest) = asset.path.split_once(directory)?;
    let (pack, path) = rest.split_once('/')?;
    (path == suffix).then_some(pack)
}

fn base(bytes: &[u8]) -> Result<HashMap<String, Variation>> {
    let pso = Pso::parse(bytes)?;
    let (_, rows) = binary::block(&pso, "CVehicleVariationData")?;
    let plate_hashes = STOCK_NAMES.map(super::hash);
    if rows.len() % 96 != 0 {
        return Err(invalid("CVehicleVariationData 行大小不是 96"));
    }
    rows.as_chunks::<96>()
        .0
        .iter()
        .map(|row| {
            let id = binary::string(&pso, row, 8)?.to_ascii_lowercase();
            let colors = binary::array(&pso, row, 16, 48)?
                .map(|color| color[8..12].to_vec())
                .collect();
            let mut plates = Vec::new();
            for plate in binary::array(&pso, row, 72, 16)? {
                let key = binary::u32_at(plate, 8)?;
                if binary::u32_at(plate, 12)? > 0
                    && let Some(i) = plate_hashes.iter().position(|&hash| hash == key)
                {
                    plates.push(i);
                }
            }
            Ok((
                id,
                Variation {
                    colors,
                    plates: unique(plates),
                },
            ))
        })
        .collect()
}

fn xml_items(asset: &Asset) -> impl Iterator<Item = (String, &str)> {
    text(&asset.data)
        .split("<modelName>")
        .skip(1)
        .filter_map(|item| {
            let (id, body) = item.split_once("</modelName>")?;
            Some((
                id.trim().to_ascii_lowercase(),
                body.split("</variationData>").next()?,
            ))
        })
}

fn xml_variant(body: &str) -> Result<Variation> {
    static INDICES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"<indices\b[^>]*>([^<]+)</indices>").unwrap_or_else(|_| unreachable!())
    });
    static PLATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"<Name>([^<]+)</Name>\s*<Value value="(\d+)"\s*/>"#)
            .unwrap_or_else(|_| unreachable!())
    });
    let colors = INDICES
        .captures_iter(body)
        .map(|m| {
            m[1].split_whitespace()
                .take(4)
                .map(|n| {
                    n.parse::<u8>()
                        .map_err(|_| invalid(format!("无效的配色索引：{n}")))
                })
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let plates = PLATE
        .captures_iter(body)
        .filter(|m| m[2].parse::<u32>().is_ok_and(|n| n > 0))
        .filter_map(|m| STOCK_NAMES.iter().position(|&name| name == &m[1]))
        .collect();
    Ok(Variation {
        colors,
        plates: unique(plates),
    })
}

fn unique(mut ids: Vec<usize>) -> Vec<usize> {
    ids.sort_unstable();
    ids.dedup();
    ids
}
