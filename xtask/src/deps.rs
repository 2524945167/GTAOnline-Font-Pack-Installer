use std::{collections::BTreeSet, path::Path, process::Command};

use serde::Deserialize;

const PROD_CRATES: &[&str] = &[
    "rage", "fontkit", "engine", "features", "install", "update", "devtools", "cli", "app",
];

fn allowed_workspace_deps(pkg: &str) -> Option<&'static [&'static str]> {
    match pkg {
        "rage" | "update" => Some(&[]),
        "fontkit" => Some(&["rage"]),
        "engine" => Some(&["rage", "fontkit"]),
        "features" => Some(&["engine", "rage", "fontkit"]),
        "install" => Some(&["features", "engine", "rage", "update"]),
        "devtools" => Some(&["rage", "fontkit", "engine", "features", "install", "update"]),
        "cli" => Some(&[
            "install", "features", "engine", "rage", "fontkit", "update", "devtools",
        ]),
        "app" => Some(&["install", "features", "engine", "rage", "fontkit", "update"]),
        "xtask" => Some(PROD_CRATES),
        _ => None,
    }
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_members: Vec<String>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    kind: Option<String>,
}

pub fn check(root: &Path) -> Result<(), String> {
    let manifest = root.join("Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .arg("--manifest-path")
        .arg(&manifest)
        .current_dir(root)
        .output()
        .map_err(|error| format!("无法执行 cargo metadata\n{error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata 失败（{}）\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("无法解析 cargo metadata 输出\n{error}"))?;
    validate(&metadata)
}

fn validate(metadata: &Metadata) -> Result<(), String> {
    let member_ids: BTreeSet<&str> = metadata
        .workspace_members
        .iter()
        .map(String::as_str)
        .collect();
    let members: Vec<&Package> = metadata
        .packages
        .iter()
        .filter(|pkg| member_ids.contains(pkg.id.as_str()))
        .collect();
    let member_names: BTreeSet<&str> = members.iter().map(|pkg| pkg.name.as_str()).collect();

    let mut violations = Vec::new();
    for pkg in members {
        let Some(allowed) = allowed_workspace_deps(&pkg.name) else {
            violations.push(format!(
                "未登记依赖方向规则的 workspace crate：{}",
                pkg.name
            ));
            continue;
        };
        for dep in &pkg.dependencies {
            if dep.name == pkg.name || !member_names.contains(dep.name.as_str()) {
                continue;
            }
            if !allowed.contains(&dep.name.as_str()) {
                let kind = dep.kind.as_deref().unwrap_or("normal");
                violations.push(format!(
                    "禁止的 workspace 依赖：{} -> {}（{kind}）；允许列表：{allowed:?}",
                    pkg.name, dep.name
                ));
            }
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!("依赖方向检查失败：\n{}", violations.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(name: &str, deps: &[&str]) -> Package {
        Package {
            id: name.to_string(),
            name: name.to_string(),
            dependencies: deps
                .iter()
                .map(|dep| Dependency {
                    name: (*dep).to_string(),
                    kind: None,
                })
                .collect(),
        }
    }

    #[test]
    fn rejects_reverse_dependency() {
        let bad = Metadata {
            packages: vec![
                pkg("engine", &["rage"]),
                pkg("features", &["engine", "install"]),
                pkg("install", &["engine"]),
            ],
            workspace_members: vec!["engine".into(), "features".into(), "install".into()],
        };
        let err = validate(&bad).err().unwrap_or_default();
        assert!(err.contains("features -> install"), "unexpected: {err}");
    }
}
