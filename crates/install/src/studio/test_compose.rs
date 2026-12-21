use std::{collections::BTreeMap, path::Path, time::Instant};

use engine::{
    compose,
    kit::{self, Locale},
};
use serde::Serialize;
use serde_json::Value;

use super::{Result, Studio};

#[derive(Serialize)]
pub struct StudioTest {
    pub problems: Vec<String>,
    pub notes: Vec<String>,
    pub changed: Vec<Changed>,
    pub ms: u128,
}

#[derive(Serialize)]
pub struct Changed {
    pub path: String,
    pub kind: &'static str,
}

pub fn test(
    home: &Path,
    game: &Path,
    id: &str,
    selected: &[String],
    params: BTreeMap<String, Value>,
    container: Option<&Path>,
    locale: Locale,
) -> StudioTest {
    let start = Instant::now();
    let mut report = StudioTest {
        problems: Vec::new(),
        notes: Vec::new(),
        changed: Vec::new(),
        ms: 0,
    };
    if let Err(err) = compose_test(
        home,
        game,
        id,
        selected,
        params,
        container,
        locale,
        &mut report,
    ) {
        report.problems.push(err.to_string());
    }
    report.ms = start.elapsed().as_millis();
    report
}

#[allow(clippy::too_many_arguments)]
fn compose_test(
    home: &Path,
    game: &Path,
    id: &str,
    selected: &[String],
    params: BTreeMap<String, Value>,
    container: Option<&Path>,
    locale: Locale,
    report: &mut StudioTest,
) -> Result<()> {
    let studio = Studio::new(home);
    let dir = studio.dir(id)?;
    let own = kit::parse_kit_json(studio.get(id)?.kit, dir, Some(crate::kit_text()))?;
    if own.id != id {
        return Err(format!("组件 ID 必须与目录名一致：{id}").into());
    }
    let mut kits: Vec<_> = crate::load_kits(&home.join("kits"))?
        .into_iter()
        .filter(|kit| kit.id != id && selected.contains(&kit.id))
        .collect();
    kits.push(own);
    let mut applied = crate::load_state(&home.join("backup")).params;
    applied.extend(params);
    let prepared = features::prepare_kits(&kits, &applied, locale)?;
    let root = features::collect_root_entries(&prepared)?;
    let inputs = features::original_inputs(home, game, container)?;
    let custom = features::schedule_font_custom(home, &prepared, &mut applied, None)?;
    let scratch = home.parent().ok_or("没有可用的试合成目录")?;
    let sandbox = tempfile::Builder::new()
        .prefix("recode-studio-")
        .tempdir_in(scratch)?;
    let result = compose::compose_with_operation(
        features::full_registry(),
        &prepared,
        &applied,
        &inputs,
        &sandbox.path().join("output"),
        custom,
    )?;
    report.notes = result.notes;
    report.changed = result
        .changed
        .into_iter()
        .map(|(path, kind)| Changed { path, kind })
        .collect();
    report.changed.extend(root.into_iter().map(|entry| {
        let kind = if game.join(&entry.to).is_file() {
            "replaced"
        } else {
            "added"
        };
        Changed {
            path: entry.to,
            kind,
        }
    }));
    Ok(())
}
