use engine::{kit::GeneratorKind, ops::CatalogEntry};

pub fn op_catalog() -> Vec<CatalogEntry> {
    let mut entries = crate::full_registry().catalog();
    for kind in GeneratorKind::ALL {
        let name = kind.as_str();
        let summary = match kind {
            GeneratorKind::Traffic => "用车流、行人和警察等参数生成城市密度配置",
            GeneratorKind::TrafficCars => "用车型、配色和车牌参数生成车流配置",
            GeneratorKind::Explosion => "用 shakeAmp、radius 和 shakeOff 参数调整爆炸范围与震动",
            GeneratorKind::NightBoost => "用 nightBoost 参数控制夜间提亮幅度",
        };
        entries.push(CatalogEntry {
            name,
            phase: "generator".into(),
            summary,
            schema: schemars::json_schema!({"type": "string", "const": name, "description": summary}),
            generator: true,
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    #[test]
    fn catalog_matches_the_supported_config_keys() {
        let entries = super::op_catalog();
        let mut names: Vec<_> = entries
            .iter()
            .filter(|entry| !entry.generator)
            .map(|entry| entry.name)
            .collect();
        names.sort_unstable();
        let mut allowed = engine::ops::ALLOWED_OPS.to_vec();
        allowed.sort_unstable();
        assert_eq!(names, allowed);
        assert_eq!(entries.iter().filter(|e| e.generator).count(), 4);
        assert!(entries.iter().all(|e| !e.summary.is_empty()));
        for entry in entries.iter().filter(|entry| !entry.generator) {
            let schema = entry.schema.as_value();
            if let Some(example) = schema["examples"].get(0) {
                let config = serde_json::Map::from_iter([(entry.name.into(), example.clone())]);
                let problems = crate::full_registry().config_problems(&config);
                assert!(problems.is_empty(), "{problems:?}");
            }
        }
    }
}
