use serde_json::{Value, json};

use super::{hash, names::Names};
use crate::Result;

pub const STOCK_NAMES: [&str; 13] = [
    "Standard White",
    "Yellow Plate",
    "Blue Plate",
    "White Plate 2",
    "Police guv plate",
    "Yankton plate",
    "Plate Mod 01",
    "Plate Mod 02",
    "Plate Mod 03",
    "Plate Mod 04",
    "Plate Mod 05",
    "Plate Mod 06",
    "Plate Mod 07",
];
const MATERIALS: [(&str, u8, u32); 2] = [("normal", 0, 0x1319_6efe), ("matte", 3, 0xf089_b18c)];

pub fn labels(names: &Names) -> Result<(Vec<Value>, Vec<Value>, Value)> {
    let mut plates = Vec::new();
    for (id, index) in [0, 4, 3, 1, 2, 5, 6, 7, 8, 9, 10, 11, 12]
        .into_iter()
        .enumerate()
    {
        let key = if index == 5 {
            hash("PROL")
        } else {
            hash(&format!("CMOD_PLA_{index}"))
        };
        plates.push(json!({"id":id,"name":names.required(key)?}));
    }
    let mut types = Vec::new();
    let mut stock = serde_json::Map::new();
    let rest = [
        ("metal", 6, "BR_STEEL"),
        ("chrome", 7, "CHROME"),
        ("gold", 8, "GOLD_P"),
        ("satin", 9, "GOLD_S"),
    ];
    for (id, value, key) in MATERIALS
        .into_iter()
        .chain(rest.map(|(id, value, key)| (id, value, hash(key))))
    {
        types.push(json!({"id":id,"name":names.required(key)?}));
        stock.insert(id.into(), json!(value));
    }
    Ok((plates, types, Value::Object(stock)))
}
