//! Command-line subcommands (`E0` in Node). Each one resolves paths and calls install/features.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use engine::kit::{self, Kit, Locale};
use install::{
    DetectedInstall, ImportProgress, InstallProgress, InstallRequest, InstallStatus, RestoreRequest,
};
use serde_json::Value;

use crate::Args;

fn text<E: ToString>(error: E) -> String {
    error.to_string()
}

fn kits(home: &Path) -> Result<Vec<Kit>, String> {
    install::load_kits(&home.join("kits")).map_err(text)
}

/// `--game`, else the saved directory, else the Steam library.
fn game_dir(args: &Args, home: &Path) -> Result<PathBuf, String> {
    args.game
        .clone()
        .or_else(|| {
            install::load_state(&home.join("backup"))
                .game_dir
                .map(PathBuf::from)
        })
        .or_else(install::detect_steam_game_dir)
        .filter(|dir| dir.is_dir())
        .ok_or_else(|| "找不到游戏目录，请用 --game 指定".to_owned())
}

fn detected(
    home: &Path,
    game: &Path,
    kits: &[Kit],
    args: &Args,
) -> Result<DetectedInstall, String> {
    let keys = install::load_keys(home, args.container.as_deref()).map_err(|e| {
        format!(
            "找不到 GTA V 密钥（{}）：{e}",
            install::KEY_FILES.join("、")
        )
    })?;
    let mut found = install::detect_installation(game, &home.join("backup"), None, Some(keys));
    found.installed = kit::migrate_replaces(kits, &found.installed);
    Ok(found)
}

pub fn list(args: &Args) -> Result<(), String> {
    let home = args.home();
    let game = game_dir(args, &home)?;
    let kits = kits(&home)?;
    let found = detected(&home, &game, &kits, args)?;
    let selected = selection(&kits, args, &found);
    let status = match found.status {
        InstallStatus::Installer => format!("本安装器安装的 {} 项", found.installed.len()),
        InstallStatus::Vanilla => "原版".into(),
        InstallStatus::Modified => "被其他工具改过（不是本安装器安装的）".into(),
        InstallStatus::Missing => "找不到 update.rpf".into(),
    };
    println!("游戏目录 {}\n当前安装：{status}", game.display());
    let params = params(&home, &found, &kits, &[])?;
    for kit in &kits {
        println!("{}", kit_line(kit, &selected, &found, &params));
    }
    println!("[✓] 本次会安装  ● 已安装");
    Ok(())
}

pub fn install(args: &Args) -> Result<(), String> {
    let home = args.home();
    let Some(wanted) = &args.kits else {
        return Err("请用 --kits 指定要安装的功能（list 查看可选项）".into());
    };
    let game = game_dir(args, &home)?;
    if let Some(out) = &args.out {
        return compose_to(&home, &game, wanted, args, out);
    }
    let kits = kits(&home)?;
    let found = detected(&home, &game, &kits, args)?;
    let kit_ids = selection(&kits, args, &found);
    let params = params(&home, &found, &kits, &args.sets)?;
    println!("游戏目录 {}", game.display());
    let names: Vec<&str> = kits
        .iter()
        .filter(|k| kit_ids.contains(&k.id))
        .map(|k| k.resolve_name(Locale::ZhCn))
        .collect();
    println!("kit：{}", names.join("、"));
    let request = InstallRequest {
        home_dir: home.clone(),
        game_dir: game,
        kit_ids,
        extra_kits: Vec::new(),
        params,
        locale: Locale::ZhCn,
        vanilla_dir: args.vanilla.clone(),
        key_container: args.container.clone(),
        product_version: Some(update::DEFAULT_VERSION.to_owned()),
        skip_process_check: args.skip_process_check,
        verify_game_files: args
            .verify_game_files
            .unwrap_or_else(|| install::load_settings(&home).1),
        crash_point: None,
    };
    let outcome = install::install(
        &request,
        Some(&|p: InstallProgress| println!("  {}", p.message)),
    )
    .map_err(text)?;
    outcome.warnings.iter().for_each(|w| println!("注意：{w}"));
    if args.timings {
        print_install_timings(&outcome);
    }
    println!(
        "{}",
        if outcome.unchanged {
            "所选组件和参数已安装，已跳过合成"
        } else {
            "完成，已写入游戏目录"
        }
    );
    Ok(())
}

fn print_install_timings(outcome: &install::InstallOutcome) {
    println!(
        "Install route: incremental={}, update2_generated={}, update2_reused={}",
        outcome.incremental, outcome.update2_generated, outcome.update2_reused
    );
    println!("Transaction: {:?}", outcome.transaction_timings);
    println!("Compose: {:?}", outcome.timings);
    for (name, count) in &outcome.readback_problems {
        println!("Readback {name}: problems {count}");
    }
}

pub fn restore(args: &Args) -> Result<(), String> {
    let home = args.home();
    let game_dir = game_dir(args, &home)?;
    let request = RestoreRequest {
        home_dir: home.clone(),
        game_dir,
        skip_process_check: args.skip_process_check,
        verify_game_files: args
            .verify_game_files
            .unwrap_or_else(|| install::load_settings(&home).1),
    };
    println!("正在还原备份 ...");
    let outcome = install::restore(
        &request,
        Some(&|p: InstallProgress| println!("  {}", p.message)),
    )
    .map_err(text)?;
    outcome.warnings.iter().for_each(|w| println!("注意：{w}"));
    println!("还原完成");
    Ok(())
}

pub fn import(args: &Args) -> Result<(), String> {
    let home = args.home();
    let file = args.file.as_deref().ok_or_else(crate::usage)?;
    let kits_dir = home.join("kits");
    let preview = install::inspect_gtakit(file, Some(&kits_dir), Locale::ZhCn).map_err(text)?;
    let replaced = preview
        .current_version
        .map(|v| format!("，替换已有的 v{v}"))
        .unwrap_or_default();
    let size = preview.total_bytes as f64 / f64::from(1 << 20);
    println!(
        "{} v{}：{} 个文件，{size:.1} MB{replaced}",
        preview.name, preview.version, preview.entry_count
    );
    if let Some(problem) = &preview.kit.problem {
        println!("注意：{problem}");
    }
    println!("导入 kit ...");
    let last = std::cell::Cell::new(0);
    let progress = |p: ImportProgress| {
        let tenth = p.done_bytes * 10 / p.total_bytes.max(1);
        if tenth > last.get() {
            last.set(tenth);
            println!("  导入 kit {}%", tenth * 10);
        }
    };
    install::import_gtakit(file, &kits_dir, Locale::ZhCn, Some(&progress)).map_err(text)?;
    println!("导入 kit 完成");
    Ok(())
}

pub fn worker(args: &Args) -> Result<(), String> {
    let file = args.file.as_deref().ok_or_else(crate::usage)?;
    let keys = install::load_keys(&args.home(), args.container.as_deref()).map_err(text)?;
    let output = features::compose_worker_config(file, keys).map_err(text)?;
    println!("update.rpf  {}", output.update.display());
    println!("update2.rpf  {}", output.update2.display());
    println!("rpf.cache  {}", output.cache.display());
    Ok(())
}

pub fn compose(args: &Args) -> Result<(), String> {
    let (Some(game), Some(kits), Some(out)) = (&args.game, &args.kits, &args.out) else {
        return Err(crate::usage());
    };
    compose_to(&args.home(), game, kits, args, out)
}

fn compose_to(
    home: &Path,
    game: &Path,
    kits: &[String],
    args: &Args,
    out: &Path,
) -> Result<(), String> {
    let output =
        features::compose_home(home, game, kits, &args.sets, out, args.container.as_deref())
            .map_err(text)?;
    for (name, report) in output.verification {
        println!(
            "{name} 回读成功，原版 {}，编辑 {}，新增或替换 {}，problems: {}",
            report.original,
            report.edits,
            report.added,
            report.problems.len()
        );
    }
    output
        .notes
        .iter()
        .for_each(|note| println!("注意：{note}"));
    println!("完成，结果在 {}", out.display());
    Ok(())
}

fn kit_line(
    kit: &Kit,
    selected: &[String],
    found: &DetectedInstall,
    params: &BTreeMap<String, Value>,
) -> String {
    let mark = match (&kit.problem, selected.contains(&kit.id)) {
        (Some(_), _) => "[!]",
        (None, true) => "[✓]",
        (None, false) => "[ ]",
    };
    let dot = if found.installed.contains(&kit.id) {
        "●"
    } else {
        " "
    };
    let problem = kit
        .problem
        .as_ref()
        .map(|p| format!("  {p}"))
        .unwrap_or_default();
    let group = kit
        .exclusive
        .as_ref()
        .map(|g| format!("（{g} 单选）"))
        .unwrap_or_default();
    let values: Vec<String> = kit
        .params
        .iter()
        .map(|p| {
            format!(
                "{}={}",
                p.id,
                shown(params.get(&p.id).unwrap_or(&p.default))
            )
        })
        .collect();
    let values = if values.is_empty() {
        String::new()
    } else {
        format!("  {}", values.join(" "))
    };
    let name = kit.resolve_name(Locale::ZhCn);
    format!(
        "{mark} {dot} {:<22} {name} v{}{problem}{group}{values}",
        kit.id, kit.version
    )
}

/// `--kits` over the installed kits (`Zn`), returned as ids in registry order.
fn selection(kits: &[Kit], args: &Args, found: &DetectedInstall) -> Vec<String> {
    let installed: Vec<String> = found
        .installed
        .iter()
        .filter(|id| kits.iter().any(|k| &k.id == *id))
        .cloned()
        .collect();
    let installed = (!installed.is_empty()).then_some(installed.as_slice());
    kit::select_cli(kits, args.kits.as_deref(), installed)
        .into_iter()
        .map(|k| k.id.clone())
        .collect()
}

/// Saved parameters, then the installed ones, then `--set` overrides.
fn params(
    home: &Path,
    found: &DetectedInstall,
    kits: &[Kit],
    sets: &[String],
) -> Result<BTreeMap<String, Value>, String> {
    let mut params = install::load_state(&home.join("backup")).params;
    params.extend(found.params.clone().unwrap_or_default());
    for arg in sets {
        let (name, value) = kit::parse_cli_set_arg(arg, kits).map_err(text)?;
        params.insert(name, value);
    }
    Ok(params)
}

fn shown(value: &Value) -> String {
    match value {
        Value::Array(items) if items.iter().all(|v| !v.is_object()) => items
            .iter()
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
            .collect::<Vec<_>>()
            .join(","),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
