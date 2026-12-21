#![allow(clippy::print_stdout)]

mod commands;
mod dev;

use std::{env, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("✗ {error}");
            ExitCode::FAILURE
        }
    }
}

/// Parsed flags shared by every subcommand.
#[derive(Default)]
pub struct Args {
    pub home: Option<PathBuf>,
    pub game: Option<PathBuf>,
    pub kits: Option<Vec<String>>,
    pub sets: Vec<String>,
    pub out: Option<PathBuf>,
    pub vanilla: Option<PathBuf>,
    pub container: Option<PathBuf>,
    pub file: Option<PathBuf>,
    pub verify_game_files: Option<bool>,
    pub skip_process_check: bool,
    pub timings: bool,
}

impl Args {
    /// `--home`, then `RUST_HOME`, then the folder of this executable (like the Node installer).
    pub fn home(&self) -> PathBuf {
        self.home
            .clone()
            .or_else(|| env::var_os("RUST_HOME").map(PathBuf::from))
            .or_else(|| env::current_exe().ok()?.parent().map(PathBuf::from))
            .unwrap_or_default()
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let Some((command, rest)) = args.split_first() else {
        return Err(usage());
    };
    if command == "dev" {
        return dev::run(rest);
    }
    if matches!(command.as_str(), "-h" | "--help")
        || rest.iter().any(|a| a == "-h" || a == "--help")
    {
        println!("{}", usage());
        return Ok(());
    }
    let args = parse(rest)?;
    match command.as_str() {
        "list" => commands::list(&args),
        "install" => commands::install(&args),
        "restore" => commands::restore(&args),
        "import" => commands::import(&args),
        "worker" => commands::worker(&args),
        "compose" => commands::compose(&args),
        _ => Err(usage()),
    }
}

fn parse(rest: &[String]) -> Result<Args, String> {
    let mut args = Args::default();
    let mut items = rest.iter();
    while let Some(item) = items.next() {
        if !item.starts_with("--") {
            if args.file.replace(PathBuf::from(item)).is_some() {
                return Err(usage());
            }
            continue;
        }
        match item.as_str() {
            "--skip-process-check" => {
                args.skip_process_check = true;
                continue;
            }
            "--timings" => {
                args.timings = true;
                continue;
            }
            _ => {}
        }
        let value = items.next().ok_or_else(usage)?;
        let path = || Some(PathBuf::from(value));
        match item.as_str() {
            "--home" => args.home = path(),
            "--game" => args.game = path(),
            "--out" => args.out = path(),
            "--vanilla" => args.vanilla = path(),
            "--container" => args.container = path(),
            "--verify-game-files" => {
                args.verify_game_files = Some(value.parse().map_err(|_| usage())?)
            }
            "--kits" => args.kits = Some(value.split(',').map(str::to_owned).collect()),
            "--set" => args.sets.push(value.clone()),
            _ => return Err(usage()),
        }
    }
    Ok(args)
}

fn usage() -> String {
    [
        "用法：",
        "  rust-cli dev",
        "  rust-cli list [--game <目录>]",
        "  rust-cli install --kits <id,...|all> [--set <参数>=<值>]... [--game <目录>] [--vanilla <目录>] [--out <目录>]",
        "  rust-cli restore [--game <目录>]",
        "安装和还原参数：--verify-game-files <true|false>、--skip-process-check（安装另支持 --timings）",
        "  rust-cli import <文件.gtakit>",
        "  rust-cli worker <build-config.json>",
        "  rust-cli compose --game <目录> --kits <id,...> [--set k=v]... --out <目录>",
        "通用参数：--home <安装器目录>（默认 RUST_HOME 或本程序所在目录）、--container <密钥容器>",
        "打开安装器窗口请运行 rust.exe",
    ]
    .join("\n")
}
