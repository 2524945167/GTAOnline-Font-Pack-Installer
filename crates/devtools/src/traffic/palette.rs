use std::{collections::HashMap, sync::LazyLock};

use rage::{crypto::joaat, pso::Pso, rsc::Ytd};
use regex::Regex;
use serde_json::{Value, json};

use super::{
    assets::Assets,
    binary, hash,
    names::{Names, object},
    plates, text,
};
use crate::{Result, invalid};

const SHOP_GROUPS: [(&str, u8); 6] = [
    ("chrome", 0),
    ("classic", 1),
    ("matte", 5),
    ("metallic", 3),
    ("metals", 4),
    ("chameleon", 7),
];
const PALETTE_ORDER: [usize; 5] = [3, 1, 2, 4, 0];

pub struct Palette {
    pub colors: Vec<Value>,
    pub groups: Vec<Value>,
    pub plates: Vec<Value>,
    pub types: Vec<Value>,
    pub stock: Value,
}

struct Paint {
    name: String,
    rgba: u32,
    fields: Value,
}

struct Row {
    index: usize,
    spec: u8,
    label: u32,
}

pub fn read(assets: &Assets, names: &Names) -> Result<Palette> {
    let mut rows = shop_rows(assets)?;
    let stock_colors = stock(assets)?;
    let old_names = Names::paint(assets)?;
    let mut labels = HashMap::new();
    for group in PALETTE_ORDER {
        for row in &rows[group] {
            labels.entry(row.index).or_insert((group, row.label));
        }
    }
    let mut colors = stock_colors
        .iter()
        .enumerate()
        .map(|(i, paint)| {
            let (group, name) = labels.get(&i).map_or_else(
                || ("rare", object(|_| json!(paint.name))),
                |&(kind, label)| {
                    (
                        if kind == 1 {
                            "metallic"
                        } else {
                            SHOP_GROUPS[kind].0
                        },
                        old_names.optional(label),
                    )
                },
            );
            json!({"i":i,"rgb":format!("#{:06x}",paint.rgba & 0xff_ffff),"group":group,"name":name})
        })
        .collect::<Vec<_>>();
    rows.push(gen9_shop(assets)?);
    let gen9 = gen9_palette(assets, names, &rows[5], &mut colors)?;
    let groups = groups(assets, names, &rows, &colors)?;
    let (plates, types, types_stock) = plates::labels(names)?;
    let stock = json!({"types":types_stock,"colors":stock_colors.into_iter().map(|c|c.fields).collect::<Vec<_>>(),"gen9":gen9});
    Ok(Palette {
        colors,
        groups,
        plates,
        types,
        stock,
    })
}

fn stock(assets: &Assets) -> Result<Vec<Paint>> {
    const HUES: [&str; 13] = [
        "black", "blue", "brown", "beige", "graphite", "green", "grey", "orange", "pink", "red",
        "silver", "white", "yellow",
    ];
    const PREFIX: [&str; 4] = [
        "none",
        "POLICE_SCANNER_PREFIX_bright",
        "POLICE_SCANNER_PREFIX_light",
        "POLICE_SCANNER_PREFIX_dark",
    ];
    let pso = Pso::parse(assets.vanilla("carcols.ymt")?)?;
    let (_, data) = binary::block(&pso, "CVehicleModelColor")?;
    if data.len() != 161 * 32 {
        return Err(invalid("CVehicleModelColor 预期 161 行"));
    }
    data.as_chunks::<32>()
        .0
        .iter()
        .map(|row| {
            let rgba = binary::u32_at(row, 8)?;
            let hue = HUES
                .get(usize::from(row[13]))
                .ok_or_else(|| invalid("无效的警用电台颜色"))?;
            let color = format!("POLICE_SCANNER_COLOUR_{hue}");
            let prefix = PREFIX
                .get(usize::from(row[14]))
                .ok_or_else(|| invalid("无效的警用电台颜色前缀"))?;
            let color_hash = binary::u32_at(row, 16)?;
            let prefix_hash = binary::u32_at(row, 20)?;
            if color_hash != hash(&color)
                || prefix_hash != if *prefix == "none" { 0 } else { hash(prefix) }
            {
                return Err(invalid("警用电台颜色标签哈希不一致"));
            }
            let name = binary::string(&pso, row, 24)?;
            let name = name
                .trim_start()
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            Ok(Paint {
                name,
                rgba,
                fields: json!([rgba, row[12], color, prefix, color_hash, prefix_hash]),
            })
        })
        .collect()
}

fn shop_rows(assets: &Assets) -> Result<Vec<Vec<Row>>> {
    let pso = Pso::parse(assets.vanilla("carmodcols.ymt")?)?;
    let root = pso.root_block();
    let block = pso.block_bytes(root)?;
    let schema = pso
        .blocks()
        .iter()
        .find(|b| b.id == root)
        .and_then(|b| pso.struct_def(b.name_hash))
        .ok_or_else(|| invalid("carmodcols.ymt 缺少主结构"))?;
    SHOP_GROUPS[..5]
        .iter()
        .map(|&(id, _)| {
            let field = schema
                .field(joaat(id.as_bytes()))
                .ok_or_else(|| invalid(format!("carmodcols.ymt 缺少 {id}")))?;
            binary::array(&pso, block, usize::from(field.offset), 24)?
                .map(|row| {
                    Ok(Row {
                        index: usize::from(row[16]),
                        spec: row[17],
                        label: hash(&binary::string(&pso, row, 8)?),
                    })
                })
                .collect()
        })
        .collect()
}

fn gen9_shop(assets: &Assets) -> Result<Vec<Row>> {
    static ITEM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"<name>([^<]+)</name>\s*<col value="(\d+)"\s*/>\s*<spec value="(\d+)""#)
            .unwrap_or_else(|_| unreachable!())
    });
    ITEM.captures_iter(text(assets.vanilla("carmodcols_gen9.meta")?))
        .map(|m| {
            Ok(Row {
                index: m[2].parse().map_err(|_| invalid("无效变色漆索引"))?,
                spec: m[3].parse().map_err(|_| invalid("无效变色漆珠光索引"))?,
                label: hash(&m[1]),
            })
        })
        .collect()
}

fn gen9_palette(
    assets: &Assets,
    names: &Names,
    rows: &[Row],
    colors: &mut Vec<Value>,
) -> Result<Vec<u32>> {
    static ITEM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"<colorName>\s*(\d+)[^<]*</colorName>\s*<rampTextureName>([^<]+)")
            .unwrap_or_else(|_| unreachable!())
    });
    let asset = assets.vanilla_asset("vehicle_paint_ramps.ytd")?;
    let ytd = match asset.resource_flags {
        Some((system, graphics)) => Ytd::parse_with_flags(&asset.data, system, graphics),
        None => Ytd::parse(&asset.data),
    }
    .map_err(|e| invalid(format!("vehicle_paint_ramps.ytd：{e}")))?;
    let mut rgb = Vec::new();
    for item in ITEM.captures_iter(text(assets.vanilla("carcols_gen9.meta")?)) {
        let i: usize = item[1].parse().map_err(|_| invalid("无效渐变索引"))?;
        let row = rows
            .iter()
            .rev()
            .find(|row| row.index == i)
            .filter(|_| i == colors.len())
            .ok_or_else(|| invalid(format!("缺少变色漆 {i}")))?;
        let samples = ramp(&ytd, item[2].trim())?;
        let middle = samples[2];
        rgb.push(middle);
        let ramp = samples.map(|value| format!("#{value:06x}"));
        colors.push(json!({"i":i,"rgb":ramp[2],"ramp":ramp,"group":"chameleon","name":names.required(row.label)?}));
    }
    if rgb.len() != 62 {
        return Err(invalid("预期 62 个 Gen9 变色漆"));
    }
    Ok(rgb)
}

fn ramp(ytd: &Ytd, texture: &str) -> Result<[u32; 5]> {
    let tex = ytd
        .find(texture)
        .filter(|t| t.width == 512 && t.height == 4 && t.format == 0x1c)
        .ok_or_else(|| invalid(format!("未知变色漆纹理格式：{texture}")))?;
    let bytes = ytd
        .mip_bytes(texture, 0)
        .map_err(|e| invalid(e.to_string()))?;
    Ok(std::array::from_fn(|i| {
        let at = ((usize::from(tex.width) - 1) * i + 2) / 4 * 4;
        u32::from_be_bytes([0, bytes[at], bytes[at + 1], bytes[at + 2]])
    }))
}

fn groups(
    assets: &Assets,
    names: &Names,
    rows: &[Vec<Row>],
    colors: &[Value],
) -> Result<Vec<Value>> {
    let menu = Names::menu(assets)?;
    let mut groups = Vec::new();
    for ((id, suffix), items) in SHOP_GROUPS.into_iter().zip(rows) {
        let tag = format!("CMOD_COL1_{suffix}");
        let items = items
            .iter()
            .enumerate()
            .map(|(i, row)| {
                Ok(json!({"row":i,"i":row.index,"spec":row.spec,"name":names.required(row.label)?}))
            })
            .collect::<Result<Vec<_>>>()?;
        groups.push(json!({"id":id,"tag":tag,"name":menu.required(hash(&tag))?,"items":items}));
    }
    let rare = colors
        .iter()
        .filter(|color| color["group"] == "rare")
        .enumerate()
        .map(|(row, color)| json!({"row":row,"i":color["i"],"name":color["name"]}))
        .collect::<Vec<_>>();
    groups.push(json!({"id":"rare","tag":null,"name":{"zh_CN":"稀有色","zh_TW":"稀有色","en":"Rare","jp":"レア","ko":"희귀 색상"},"items":rare}));
    Ok(groups)
}
