use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use super::{error::KitError, locale::Locale, model::Kit};

/// Result of validating and deep-merging selected kits (`ef` in Node).
#[derive(Debug, Clone, PartialEq)]
pub struct MergeResult {
    pub config: Map<String, Value>,
    pub errors: Vec<String>,
    /// Values a higher-priority (imported) kit took over from another kit.
    pub notes: Vec<String>,
}

impl MergeResult {
    pub fn into_config(self) -> Result<Map<String, Value>, KitError> {
        if self.errors.is_empty() {
            Ok(self.config)
        } else {
            Err(KitError::Conflicts(self.errors))
        }
    }
}

/// Validates kit compatibility, target-path collisions, config scalar conflicts, explicit conflicts,
/// and exclusive-group duplicates while deep-merging all kit configs (`ef` in Node).
pub fn merge_and_validate(kits: &[Kit], locale: Locale) -> Result<MergeResult, KitError> {
    let mut merge = Merge {
        kits,
        locale,
        owners: BTreeMap::new(),
        errors: Vec::new(),
        notes: Vec::new(),
    };
    for kit in kits {
        if let Some(problem) = &kit.problem {
            merge
                .errors
                .push(format!("「{}」{problem}", kit.resolve_name(locale)));
        }
    }

    // Lower priority first, so an imported kit lands on top; built-in kits keep their order.
    let mut ordered: Vec<&Kit> = kits.iter().collect();
    ordered.sort_by_key(|kit| kit.priority);
    let mut path_owners: BTreeMap<String, &Kit> = BTreeMap::new();
    let mut merged = Map::new();
    for kit in ordered {
        for target in collect_target_paths(kit)? {
            match path_owners.get(&target) {
                Some(prev) if prev.priority == kit.priority => merge.errors.push(format!(
                    "「{}」和「{}」都替换了 {target}",
                    kit.resolve_name(locale),
                    prev.resolve_name(locale)
                )),
                _ => {
                    path_owners.insert(target, kit);
                }
            }
        }
        merge.object(&mut merged, &kit.config, "config", kit);
    }

    check_explicit_conflicts(kits, locale, &mut merge.errors);
    check_exclusive_groups(kits, locale, &mut merge.errors);

    Ok(MergeResult {
        config: merged,
        errors: merge.errors,
        notes: merge.notes,
    })
}

/// Collects normalized lowercase backslash target paths written by a kit (`h0` + `Zl` in Node).
pub fn collect_target_paths(kit: &Kit) -> Result<Vec<String>, KitError> {
    let mut raw = Vec::new();
    collect_object_keys(&kit.config, "files", &mut raw);
    collect_object_keys(&kit.config, "replaceFiles", &mut raw);
    collect_array_path_field(&kit.config, "mounts", &mut raw);
    collect_array_path_field(&kit.config, "rpfReplace", &mut raw);
    collect_tree_targets(&kit.config, &mut raw)?;
    collect_root_targets(&kit.config, &mut raw)?;

    Ok(raw
        .into_iter()
        .map(|p| p.replace('/', "\\").to_lowercase())
        .collect())
}

fn collect_object_keys(config: &Map<String, Value>, key: &str, out: &mut Vec<String>) {
    if let Some(obj) = config.get(key).and_then(Value::as_object) {
        out.extend(obj.keys().cloned());
    }
}

fn collect_array_path_field(config: &Map<String, Value>, key: &str, out: &mut Vec<String>) {
    if let Some(arr) = config.get(key).and_then(Value::as_array) {
        for item in arr {
            if let Some(path) = item.get("path").and_then(Value::as_str) {
                out.push(path.to_string());
            }
        }
    }
}

fn collect_tree_targets(
    config: &Map<String, Value>,
    out: &mut Vec<String>,
) -> Result<(), KitError> {
    let Some(trees) = config.get("trees").and_then(Value::as_array) else {
        return Ok(());
    };
    for tree in trees {
        let Some(from) = tree.get("from").and_then(Value::as_str) else {
            continue;
        };
        let to = tree.get("to").and_then(Value::as_str).unwrap_or("");
        let root = Path::new(from);
        for file in walk_files(root)? {
            let rel = relative_slash(root, &file);
            out.push(format!("{to}/{rel}"));
        }
    }
    Ok(())
}

fn collect_root_targets(
    config: &Map<String, Value>,
    out: &mut Vec<String>,
) -> Result<(), KitError> {
    if let Some(root_files) = config.get("rootFiles").and_then(Value::as_object) {
        for key in root_files.keys() {
            out.push(format!("root/{key}"));
        }
    }
    if let Some(root_trees) = config.get("rootTrees").and_then(Value::as_array) {
        for tree in root_trees {
            let Some(from) = tree.get("from").and_then(Value::as_str) else {
                continue;
            };
            let root = Path::new(from);
            for file in walk_files(root)? {
                let rel = relative_slash(root, &file);
                out.push(format!("root/{rel}"));
            }
        }
    }
    Ok(())
}

fn walk_files(dir: &Path) -> Result<Vec<PathBuf>, KitError> {
    let mut files = Vec::new();
    walk_files_into(dir, &mut files)?;
    Ok(files)
}

fn walk_files_into(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), KitError> {
    let mut entries = Vec::new();
    let read_dir = fs::read_dir(dir).map_err(|source| KitError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    for entry in read_dir {
        let entry = entry.map_err(|source| KitError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        entries.push(entry);
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let ft = entry.file_type().map_err(|source| KitError::Io {
            path: path.clone(),
            source,
        })?;
        if ft.is_dir() {
            walk_files_into(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn relative_slash(base: &Path, file: &Path) -> String {
    let rel = file.strip_prefix(base).unwrap_or(file);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

struct Merge<'a> {
    kits: &'a [Kit],
    locale: Locale,
    owners: BTreeMap<String, String>,
    errors: Vec<String>,
    notes: Vec<String>,
}

impl Merge<'_> {
    fn object(
        &mut self,
        target: &mut Map<String, Value>,
        incoming: &Map<String, Value>,
        prefix: &str,
        kit: &Kit,
    ) {
        for (k, v) in incoming {
            let path = format!("{prefix}.{k}");
            match target.get_mut(k) {
                None => {
                    record_ownership(&path, v, &kit.id, &mut self.owners);
                    target.insert(k.clone(), v.clone());
                }
                Some(existing) => self.value(existing, v, &path, kit),
            }
        }
    }

    fn value(&mut self, existing: &mut Value, incoming: &Value, path: &str, kit: &Kit) {
        match (existing, incoming) {
            (Value::Array(dst), Value::Array(src)) => dst.extend(src.iter().cloned()),
            (Value::Object(dst), Value::Object(src)) => self.object(dst, src, path, kit),
            (lhs, rhs) if !json_semantically_equal(lhs, rhs) => {
                let prev = self
                    .owners
                    .get(path)
                    .and_then(|id| self.kits.iter().find(|k| &k.id == id));
                let (cur_name, prev_name) = (
                    kit.resolve_name(self.locale),
                    prev.map_or("", |k| k.resolve_name(self.locale)),
                );
                if prev.is_some_and(|prev| prev.priority < kit.priority) {
                    let shown = path.strip_prefix("config.").unwrap_or(path);
                    self.notes.push(format!(
                        "[覆盖] {shown}：以「{cur_name}」为准，「{prev_name}」的改动未生效"
                    ));
                    *lhs = rhs.clone();
                    record_ownership(path, rhs, &kit.id, &mut self.owners);
                } else {
                    self.errors
                        .push(format!("「{cur_name}」和「{prev_name}」都修改了 {path}"));
                }
            }
            _ => {}
        }
    }
}

fn record_ownership(
    path: &str,
    value: &Value,
    kit_id: &str,
    owners: &mut BTreeMap<String, String>,
) {
    owners.insert(path.to_string(), kit_id.to_string());
    if let Value::Object(obj) = value {
        for (k, v) in obj {
            record_ownership(&format!("{path}.{k}"), v, kit_id, owners);
        }
    }
}

fn check_explicit_conflicts(kits: &[Kit], locale: Locale, errors: &mut Vec<String>) {
    for kit in kits {
        for conflict_id in &kit.conflicts {
            if let Some(other) = kits.iter().find(|k| k.id == *conflict_id) {
                errors.push(format!(
                    "「{}」不能和「{}」同时使用",
                    kit.resolve_name(locale),
                    other.resolve_name(locale)
                ));
            }
        }
    }
}

fn check_exclusive_groups(kits: &[Kit], locale: Locale, errors: &mut Vec<String>) {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for kit in kits {
        let Some(group) = kit.exclusive.as_deref() else {
            continue;
        };
        let name = kit.resolve_name(locale);
        if let Some((_, members)) = groups.iter_mut().find(|(g, _)| *g == group) {
            members.push(name);
        } else {
            groups.push((group, vec![name]));
        }
    }
    for (_, members) in groups {
        if members.len() > 1 {
            errors.push(format!("{} 只能选一个", members.join("、")));
        }
    }
}

/// JSON value equality aligned with JS `JSON.stringify(a) === JSON.stringify(b)` (e.g. `1 == 1.0`).
fn json_semantically_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(fx), Some(fy)) => fx == fy,
            _ => x == y,
        },
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y.iter())
                    .all(|(lx, ly)| json_semantically_equal(lx, ly))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, vx)| y.get(k).is_some_and(|vy| json_semantically_equal(vx, vy)))
        }
        _ => false,
    }
}
