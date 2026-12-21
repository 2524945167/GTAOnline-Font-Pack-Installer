use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};

use super::{
    Options,
    assets::Assets,
    names::{Names, spaces},
    palette, read_json,
    variations::{Stock, Variation},
    write_file,
};
use crate::{Result, invalid};

pub fn write(
    options: &Options<'_>,
    assets: &Assets,
    names: &Names,
    vehicles: &[Value],
    stock: &Stock<'_>,
    scan: &Value,
) -> Result<()> {
    let fallback = default_mounted(options);
    let reference = read_json(options.mounted_from.unwrap_or(&fallback))?;
    let mounted: BTreeSet<_> = reference
        .pointer("/config/files")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("参考 kit 缺少 config.files"))?
        .keys()
        .filter_map(|path| path.split('/').nth(2))
        .collect();
    let palette = palette::read(assets, names)?;
    let built = build_styles(assets, vehicles, stock, scan, &mounted)?;
    for pack in built.copies {
        let asset = stock
            .sources
            .get(pack)
            .and_then(|source| source.original)
            .ok_or_else(|| invalid(format!("缺少 {pack} 原版 carvariations.meta")))?;
        write_file(
            options.out,
            &format!("carvariations/{pack}/carvariations.meta"),
            &asset.data,
        )?;
    }
    let appearance = json!({"palette":palette.colors,"plates":palette.plates,"custom":{"base":223,"max":32},
        "types":palette.types,"vehicles":built.styles,"groups":palette.groups});
    let sources = json!({"routes":built.routes,"mounted":mounted});
    // These three JSON files use compact JSON.stringify output.
    write_file(
        options.out,
        "appearance.json",
        &serde_json::to_vec(&appearance)?,
    )?;
    write_file(
        options.out,
        "appearance-sources.json",
        &serde_json::to_vec(&sources)?,
    )?;
    write_file(
        options.out,
        "color-stock.json",
        &serde_json::to_vec(&palette.stock)?,
    )
}

struct Styles<'a> {
    styles: Map<String, Value>,
    routes: Map<String, Value>,
    copies: BTreeSet<&'a str>,
}

fn build_styles<'a>(
    assets: &Assets,
    vehicles: &'a [Value],
    stock: &Stock<'a>,
    scan: &Value,
    mounted: &BTreeSet<&str>,
) -> Result<Styles<'a>> {
    let mut styles = Map::new();
    let mut routes = Map::new();
    let mut copies = BTreeSet::new();
    for vehicle in vehicles {
        let id = vehicle["id"]
            .as_str()
            .ok_or_else(|| invalid("车型目录缺少 id"))?;
        let pack = vehicle["pack"].as_str();
        let actual = pack.or_else(|| infer_pack(stock, id));
        let source = actual.and_then(|pack| stock.sources.get(pack));
        let variant = if actual.is_some() {
            source.and_then(|source| source.variants.get(id))
        } else {
            stock.base.get(id)
        };
        let styleable = variant.is_some()
            && actual.is_none_or(|pack| mounted.contains(pack) || assets.patch_dirs.contains(pack));
        if let Some(pack) = actual {
            if actual != vehicle["pack"].as_str() {
                routes.insert(id.into(), json!(pack));
            }
            if styleable && source.is_some_and(|source| source.patch.is_none()) {
                copies.insert(pack);
            }
        }
        let scan = scan["vehicles"]
            .get(id)
            .ok_or_else(|| invalid(format!("涂装扫描缺少车型 {id}")))?;
        styles.insert(id.into(), style(id, variant, styleable, scan)?);
    }
    Ok(Styles {
        styles,
        routes,
        copies,
    })
}

fn default_mounted(options: &Options<'_>) -> PathBuf {
    let suffix = Path::new("traffic/traffic-variant-nm/kit.json");
    options
        .out
        .ancestors()
        .find(|p| p.file_name().is_some_and(|name| name == "kits"))
        .map_or_else(
            || options.vanilla.with_file_name("kits").join(suffix),
            |path| path.join(suffix),
        )
}

fn infer_pack<'a>(stock: &Stock<'a>, id: &str) -> Option<&'a str> {
    if stock.base.contains_key(id) {
        return None;
    }
    stock
        .sources
        .iter()
        .find_map(|(&pack, source)| source.variants.contains_key(id).then_some(pack))
}

fn style(id: &str, variant: Option<&Variation>, styleable: bool, scan: &Value) -> Result<Value> {
    let blank = Variation::default();
    let stock = variant.unwrap_or(&blank);
    let native = scan["trafficUsableNativeCount"]
        .as_u64()
        .filter(|&value| value >= 2)
        .unwrap_or_default();
    let mut item = json!({"colors":stock.colors,"liveries":native,"plates":stock.plates,"styleable":styleable});
    if native >= 2
        && let Some(list) = scan["liveries"].as_array()
        && list.iter().any(|entry| entry["named"] == true)
    {
        if list.len() as u64 != native {
            return Err(invalid(format!("{id} 原厂涂装名称数量不符")));
        }
        let names = list
            .iter()
            .map(|entry| {
                let name = &entry["name"];
                if entry["named"] != true
                    || ["zh_CN", "zh_TW", "en", "jp", "ko"]
                        .iter()
                        .any(|lang| name[*lang].as_str().is_none_or(str::is_empty))
                {
                    return Err(invalid(format!("{id} 缺少涂装五语名称")));
                }
                Ok(Value::Object(
                    name.as_object()
                        .into_iter()
                        .flatten()
                        .filter_map(|(key, value)| {
                            value
                                .as_str()
                                .map(|value| (key.clone(), json!(spaces(value))))
                        })
                        .collect(),
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        item["liveryNames"] = json!(names);
    }
    if let Some(value) = scan["trafficUsableLivery2Count"]
        .as_u64()
        .filter(|&value| value >= 2)
    {
        item["livery2"] = json!(value);
    }
    Ok(item)
}
