use std::{collections::BTreeSet, fs, path::Path};

use engine::kit::{self, Features, Kit, KitTextTable, Locale, LocalizedText};
use serde_json::Value;

use crate::{Result, walk_files};

#[derive(Default)]
pub struct Verification {
    pub kits: usize,
    pub problems: Vec<String>,
    pub conflicts: Vec<String>,
}

pub fn verify(root: &Path, features: Option<&Path>) -> Result<Verification> {
    let mut report = Verification::default();
    let root = root.canonicalize()?;
    let kits_root = if root.join("kits").is_dir() {
        root.join("kits")
    } else {
        root.clone()
    };
    let text_path = [
        root.join("kit-text.json"),
        root.join("..").join("kit-text.json"),
    ]
    .into_iter()
    .find(|path| path.is_file());
    let table = text_path
        .as_deref()
        .map(KitTextTable::from_file)
        .transpose()?;
    let table = table.as_ref().unwrap_or_else(|| install::kit_text());
    let kits = match install::load_kits(&kits_root) {
        Ok(kits) => kits,
        Err(error) => {
            report.problems.push(error.to_string());
            load_individually(&kits_root, table, &mut report.problems)?
        }
    };
    report.kits = kits.len();
    if kits.is_empty() {
        report.problems.push("找不到套件".into());
    }
    for kit in &kits {
        // Loading already merged kit-text.json, so a field still lacking a locale map has no
        // translation from either source.
        for (field, text) in [("名称", &kit.name), ("说明", &kit.desc)] {
            if !matches!(text, LocalizedText::Map(_)) {
                report
                    .problems
                    .push(format!("{}：{field}没有多语言文本", kit.id));
            }
        }
        check_data(kit, &mut report.problems)?;
    }
    let feature_path = root.join("features.json");
    let sibling = root.join("..").join("features.json");
    let features = features.or_else(|| {
        [&feature_path, &sibling]
            .into_iter()
            .find(|path| path.is_file())
            .map(std::path::PathBuf::as_path)
    });
    if let Some(features) = features {
        let raw = fs::read_to_string(features)?;
        match kit::parse_features_str(&raw, &kits) {
            Ok(features) => check_features(&features, &kits, &mut report.problems),
            Err(err) => report.problems.push(err.to_string()),
        }
    }
    report.conflicts = conflicts(&kits);
    Ok(report)
}

fn load_individually(
    root: &Path,
    table: &KitTextTable,
    problems: &mut Vec<String>,
) -> Result<Vec<Kit>> {
    let mut kits = Vec::new();
    let mut sources = BTreeSet::new();
    for path in walk_files(root, &|_| false)? {
        let file = Path::new(&path);
        if file.file_name().is_none_or(|name| name != "kit.json") {
            continue;
        }
        let Some(dir) = root.join(file).parent().map(Path::to_owned) else {
            continue;
        };
        if sources.iter().any(|parent| dir.starts_with(parent)) {
            continue;
        }
        sources.insert(dir.clone());
        match kit::load_kit_from_dir(&dir, Some(table)) {
            Ok(kit) => kits.push(kit),
            Err(err) => problems.push(err.to_string()),
        }
    }
    let (mut ids, mut params) = (BTreeSet::new(), BTreeSet::new());
    for kit in &kits {
        if !ids.insert(&kit.id) {
            problems.push(format!("套件 ID 重复：{}", kit.id));
        }
        for param in &kit.params {
            if !params.insert(&param.id) {
                problems.push(format!("参数 ID 重复：{}", param.id));
            }
        }
    }
    Ok(kits)
}

fn check_features(features: &Features, kits: &[Kit], problems: &mut Vec<String>) {
    let known: BTreeSet<_> = kits.iter().map(|kit| &kit.id).collect();
    for item in features.pages.iter().flat_map(|page| &page.items) {
        let direct = item
            .kits
            .iter()
            .chain(item.children.iter().flat_map(|child| &child.kits));
        let options = item
            .options
            .iter()
            .flat_map(|opt| opt.kits.iter().chain(&opt.requires_kits));
        let mapped = item
            .kits_by
            .iter()
            .chain(item.options.iter().filter_map(|opt| opt.kits_by.as_ref()))
            .flat_map(|map| map.map.iter().flat_map(|(_, ids)| ids));
        for id in direct.chain(options).chain(mapped).collect::<BTreeSet<_>>() {
            if !known.contains(id) {
                problems.push(format!("features.json / {}：找不到套件 {id}", item.id));
            }
        }
    }
}

fn check_data(kit: &Kit, problems: &mut Vec<String>) -> Result<()> {
    let raw = fs::read_to_string(kit.dir.join("kit.json"))?;
    let raw: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    fn visit(value: &Value, kit: &Kit, missing: &mut BTreeSet<String>) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| visit(item, kit, missing)),
            Value::Object(fields) => fields.values().for_each(|item| visit(item, kit, missing)),
            Value::String(text) => {
                let rel = text
                    .strip_prefix("kit:")
                    .map(|s| s.trim_start_matches(['/', '\\']))
                    .or_else(|| text.starts_with("data/").then_some(text))
                    .or_else(|| text.starts_with("data\\").then_some(text));
                if let Some(rel) = rel
                    && !kit.dir.join(rel.replace('\\', "/")).exists()
                {
                    missing.insert(rel.to_owned());
                }
            }
            _ => {}
        }
    }
    let mut missing = BTreeSet::new();
    if let Some(config) = raw.get("config") {
        visit(config, kit, &mut missing);
    }
    for param in &kit.params {
        for rel in param.catalog.iter().chain(&param.appearance) {
            if !kit.dir.join(rel).is_file() {
                missing.insert(rel.clone());
            }
        }
    }
    if let Some(problem) = &kit.problem {
        problems.push(format!("{}：{problem}", kit.id));
    }
    problems.extend(
        missing
            .into_iter()
            .map(|path| format!("{}：缺少数据 {path}", kit.id)),
    );
    Ok(())
}

fn conflicts(kits: &[Kit]) -> Vec<String> {
    let mut result = Vec::new();
    let mut sorted: Vec<_> = kits
        .iter()
        .filter(|kit| kit.problem.is_none())
        .cloned()
        .collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    for (i, a) in sorted.iter().enumerate() {
        for b in &sorted[i + 1..] {
            let pair = format!("{} × {}", a.id, b.id);
            match kit::merge_and_validate(&[a.clone(), b.clone()], Locale::ZhCn) {
                Ok(merged) if !merged.errors.is_empty() => {
                    result.push(format!("{pair}：{}", merged.errors.join("；")))
                }
                Err(err) => result.push(format!("{pair}：{err}")),
                _ => {}
            }
        }
    }
    result
}
