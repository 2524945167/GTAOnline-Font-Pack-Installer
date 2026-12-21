use std::{fmt::Write, fs};

use serde_json::{Value, json};

pub(super) fn run(args: &[String]) -> super::CliResult {
    let catalog = serde_json::to_value(features::op_catalog()).map_err(|e| e.to_string())?;
    match args {
        [flag] if flag == "--json" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&catalog).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        [flag, output] if flag == "--md" => {
            fs::write(output, markdown(&catalog)).map_err(|e| e.to_string())
        }
        _ => Err("用法：rust-cli dev kit schema --json 或 --md <输出文件>".into()),
    }
}

fn markdown(catalog: &Value) -> String {
    let mut doc = String::from(
        "# 操作参考\n\n由安装器的程序定义生成（`rust-cli dev kit schema --md`）。每个示例都能直接试合成；示例里有 `kit:data/…` 的，要先把对应的文件放进组件。\n",
    );
    for op in catalog.as_array().into_iter().flatten() {
        let name = op["name"].as_str().unwrap_or_default();
        let phase = op["phase"].as_str().unwrap_or_default();
        let summary = op["summary"].as_str().unwrap_or_default();
        let schema = &op["schema"];
        let _ = writeln!(doc, "\n## {name}\n\n阶段为 {phase}。{summary}。");
        if let Some(keys) = schema["x-keys"].as_array() {
            doc.push_str("\n自己填写的键：\n\n");
            for (level, key) in keys.iter().filter_map(Value::as_str).enumerate() {
                let _ = writeln!(doc, "{}. {key}", level + 1);
            }
        }
        doc.push_str("\n| 字段 | 类型 | 必填 | 说明 |\n| --- | --- | --- | --- |\n");
        fields(&mut doc, schema, "");
        if let Some(defs) = schema["$defs"].as_object() {
            for (type_name, def) in defs {
                fields(&mut doc, def, &format!("{type_name}."));
            }
        }
        let value = schema["examples"]
            .get(0)
            .cloned()
            .unwrap_or_else(|| example(schema, schema));
        let template = if op["generator"] == true {
            json!({"generator": value})
        } else {
            json!({"config": {(name): value}})
        };
        let _ = writeln!(
            doc,
            "\n最小示例\n\n\x60\x60\x60json\n{}\n\x60\x60\x60",
            serde_json::to_string_pretty(&template).unwrap_or_default()
        );
    }
    doc
}

fn fields(out: &mut String, schema: &Value, prefix: &str) {
    if let Some(properties) = schema["properties"].as_object() {
        for (name, property) in properties {
            let required = schema["required"]
                .as_array()
                .is_some_and(|keys| keys.iter().any(|key| key == name));
            row(out, &format!("{prefix}{name}"), property, required);
        }
    } else {
        let schema = schema.get("additionalProperties").unwrap_or(schema);
        row(
            out,
            if prefix.is_empty() {
                "配置值"
            } else {
                prefix.trim_end_matches('.')
            },
            schema,
            false,
        );
    }
}

fn row(out: &mut String, name: &str, schema: &Value, required: bool) {
    let kind = schema_type(schema);
    let description = schema["description"]
        .as_str()
        .unwrap_or("")
        .replace(['\n', '|'], " ");
    let _ = writeln!(
        out,
        "| {name} | {kind} | {} | {description} |",
        if required { "是" } else { "否" }
    );
}

fn schema_type(schema: &Value) -> String {
    if let Some(kind) = schema["type"].as_str() {
        return kind.to_owned();
    }
    if let Some(reference) = schema["$ref"].as_str() {
        return reference.rsplit('/').next().unwrap_or(reference).to_owned();
    }
    if let Some(types) = schema["type"].as_array() {
        return types
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" / ");
    }
    if let Some(items) = schema["anyOf"]
        .as_array()
        .or_else(|| schema["oneOf"].as_array())
    {
        return items
            .iter()
            .map(|item| match item["title"].as_str() {
                Some(title) => format!("{}（{title}）", schema_type(item)),
                None => schema_type(item),
            })
            .collect::<Vec<_>>()
            .join(" / ");
    }
    "任意 JSON".to_owned()
}

fn example(schema: &Value, root: &Value) -> Value {
    if let Some(reference) = schema["$ref"]
        .as_str()
        .and_then(|value| value.strip_prefix('#'))
        && let Some(resolved) = root.pointer(reference)
    {
        return example(resolved, root);
    }
    if let Some(value) = schema
        .get("const")
        .or_else(|| schema.get("default"))
        .or_else(|| schema["enum"].get(0))
    {
        return value.clone();
    }
    if let Some(first) = schema["anyOf"].get(0).or_else(|| schema["oneOf"].get(0)) {
        return example(first, root);
    }
    match schema["type"].as_str() {
        Some("object") => Value::Object(
            schema["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|name| (name.to_owned(), example(&schema["properties"][name], root)))
                .collect(),
        ),
        Some("array") => {
            if let Some(items) = schema["prefixItems"].as_array() {
                return Value::Array(items.iter().map(|item| example(item, root)).collect());
            }
            Value::Array(
                (0..schema["minItems"].as_u64().unwrap_or(0))
                    .map(|_| example(&schema["items"], root))
                    .collect(),
            )
        }
        Some("string") => json!("示例"),
        Some("integer" | "number") => schema.get("minimum").cloned().unwrap_or(json!(0)),
        Some("boolean") => json!(true),
        _ => Value::Null,
    }
}
