#![allow(clippy::print_stdout)]

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use xtask::check;
use xtask::oracle::{self, Config, Request};

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    match args.as_slice() {
        [command] if command == "check" => check::run(&workspace_root()?),
        [command, action, options @ ..] if command == "oracle" && action == "demo" => {
            let request = demo_request(options)?;
            let config = Config::load(&workspace_root()?).map_err(|error| error.to_string())?;
            let run = oracle::run_node(&config, &request).map_err(|error| error.to_string())?;
            println!("运行目录 {}", run.directory.display());
            println!("Node CLI 耗时 {:.2?}", run.elapsed);
            for (name, path) in run.archives.paths() {
                println!("{name}  {}", path.display());
            }
            if !run.archives.update2_generated {
                println!("update2.rpf 沿用原版基线，Node 没有重打包该归档。");
            }
            Ok(())
        }
        [command, action, id] if command == "oracle" && action == "clean" => {
            let config = Config::load(&workspace_root()?).map_err(|error| error.to_string())?;
            oracle::clean(&config, id).map_err(|error| error.to_string())
        }
        [command, action, left, right] if command == "oracle" && action == "compare" => {
            compare(Path::new(left), Path::new(right))
        }
        [command, action, options @ ..] if command == "oracle" && action == "diff" => diff(options),
        _ => Err("用法 cargo xtask check | oracle demo | oracle clean <运行目录名> | oracle compare <a.rpf> <b.rpf> | oracle diff --kits <ids> [--set k=v]".into()),
    }
}

fn diff(options: &[String]) -> Result<(), String> {
    if !options
        .as_chunks::<2>()
        .0
        .iter()
        .any(|[flag, _]| flag == "--kits")
    {
        return Err("用法 cargo xtask oracle diff --kits <ids> [--set k=v]".into());
    }
    let request = demo_request(options)?;
    let config = Config::load(&workspace_root()?).map_err(|error| error.to_string())?;
    let report = oracle::run_diff(config, request)?;
    for difference in &report.differences {
        println!(
            "{}/{}  {}",
            difference.archive, difference.entry, difference.detail
        );
    }
    println!(
        "Node {:.3?}，Rust {:.3?}，逻辑差异 {}，update2 重建 Node/Rust {}/{}",
        report.node_elapsed,
        report.rust_elapsed,
        report.differences.len(),
        report.update2_generated.0,
        report.update2_generated.1
    );
    if report.differences.is_empty() {
        Ok(())
    } else {
        Err("合成对照发现逻辑差异".into())
    }
}

fn compare(left: &Path, right: &Path) -> Result<(), String> {
    let config = Config::load(&workspace_root()?).map_err(|error| error.to_string())?;
    let comparator =
        oracle::RpfComparator::from_config(&config).map_err(|error| error.to_string())?;
    let report = comparator
        .compare_paths(left, right)
        .map_err(|error| error.to_string())?;
    for difference in &report.differences {
        println!("{}  {}", difference.entry, difference.detail);
    }
    println!(
        "完全相同 {}，仅左侧 {}，仅右侧 {}，内容不同 {}，仅存储字节不同 {}",
        report.equal, report.only_left, report.only_right, report.different, report.storage_only
    );
    Ok(())
}

fn workspace_root() -> Result<PathBuf, String> {
    let output = Command::new(env!("CARGO"))
        .args(["locate-project", "--workspace", "--message-format", "plain"])
        .output()
        .map_err(|error| format!("无法启动 Cargo\n{error}"))?;
    if !output.status.success() {
        return Err(format!(
            "无法定位 workspace\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let manifest = String::from_utf8(output.stdout)
        .map_err(|error| format!("Cargo 返回的路径不是 UTF-8\n{error}"))?;
    Path::new(manifest.trim_end())
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "Cargo 没有返回 workspace 根目录".into())
}

fn demo_request(mut args: &[String]) -> Result<Request, String> {
    let mut request = Request {
        kits: vec!["tweak-nohalloween".into()],
        parameters: Vec::new(),
        requested_kits_only: true,
    };
    while let [option, value, tail @ ..] = args {
        match option.as_str() {
            "--kits" => {
                request.kits = value.split(',').map(str::to_owned).collect();
                request.requested_kits_only = false;
            }
            "--set" => request.parameters.push(value.clone()),
            _ => return Err(format!("未知演示选项 {option}")),
        }
        args = tail;
    }
    if let [option] = args {
        return Err(format!("演示选项缺少值 {option}"));
    }
    Ok(request)
}
