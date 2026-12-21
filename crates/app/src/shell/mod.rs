//! Process shells (Tauri window and local HTTP server) plus shared CLI/environment parsing.

pub mod assets;
pub mod events;
pub mod host;
pub mod http;
pub mod tauri;
pub mod window;

use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

use app::backend::Options;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Tauri,
    Browser,
    Serve(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    pub mode: Mode,
    pub web_root: Option<PathBuf>,
    pub open_file: Option<PathBuf>,
}

pub fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut mode = None;
    let mut web_root = None;
    let mut open_file = None;

    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--browser" {
            if mode.is_some() {
                return Err("不能同时指定 --browser 和 --serve".into());
            }
            mode = Some(Mode::Browser);
        } else if arg == "--serve" {
            if mode.is_some() {
                return Err("不能同时指定 --browser 和 --serve".into());
            }
            i += 1;
            let raw = args.get(i).ok_or("--serve 需要指定端口号")?;
            let port = raw
                .parse::<u16>()
                .map_err(|_| format!("无效端口号：{raw}"))?;
            mode = Some(Mode::Serve(port));
        } else if let Some(raw) = arg.strip_prefix("--serve=") {
            if mode.is_some() {
                return Err("不能同时指定 --browser 和 --serve".into());
            }
            let port = raw
                .parse::<u16>()
                .map_err(|_| format!("无效端口号：{raw}"))?;
            mode = Some(Mode::Serve(port));
        } else if arg == "--web-root" {
            i += 1;
            let raw = args.get(i).ok_or("--web-root 需要指定目录路径")?;
            web_root = Some(PathBuf::from(raw));
        } else if let Some(raw) = arg.strip_prefix("--web-root=") {
            if raw.is_empty() {
                return Err("--web-root 需要指定目录路径".into());
            }
            web_root = Some(PathBuf::from(raw));
        } else if is_gtakit(arg) && open_file.is_none() {
            open_file = Some(PathBuf::from(arg));
        }
        i += 1;
    }

    Ok(Cli {
        mode: mode.unwrap_or(Mode::Tauri),
        web_root,
        open_file,
    })
}

pub fn gtakit_arg(args: &[String]) -> Option<String> {
    args.iter().skip(1).find(|a| is_gtakit(a)).cloned()
}

fn is_gtakit(arg: &str) -> bool {
    arg.to_ascii_lowercase().ends_with(".gtakit")
}

/// `RUST_HOME` points a development run at a test home; installed copies use the exe's folder.
pub fn build_options(open_file: Option<PathBuf>) -> Options {
    let exe = env::current_exe().ok();
    let home = env::var_os("RUST_HOME")
        .map(PathBuf::from)
        .or_else(|| exe.as_deref().and_then(Path::parent).map(Path::to_path_buf))
        .unwrap_or_default();
    Options {
        home,
        gui_exe: exe,
        key_container: env::var_os("RUST_KEY_CONTAINER").map(PathBuf::from),
        vanilla_dir: env::var_os("RUST_VANILLA").map(PathBuf::from),
        open_file,
        check_updates: env::var_os("RUST_NO_UPDATE_CHECK").is_none(),
    }
}

/// Launches a path or URL with the OS shell without invoking cmd.exe quoting rules.
pub fn open_with_os(target: &OsStr) {
    let _ = Command::new("explorer.exe").arg(target).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_default_tauri_and_gtakit() {
        let cli = parse_args(&vec_s(&["rust.exe", r"D:\mods\demo.GTAKIT"]));
        assert_eq!(
            cli,
            Ok(Cli {
                mode: Mode::Tauri,
                web_root: None,
                open_file: Some(PathBuf::from(r"D:\mods\demo.GTAKIT")),
            })
        );
    }

    #[test]
    fn parses_browser_and_web_root() {
        let cli = parse_args(&vec_s(&[
            "rust.exe",
            "--browser",
            "--web-root",
            r"D:\web\dist",
            "pack.gtakit",
        ]));
        assert_eq!(
            cli,
            Ok(Cli {
                mode: Mode::Browser,
                web_root: Some(PathBuf::from(r"D:\web\dist")),
                open_file: Some(PathBuf::from("pack.gtakit")),
            })
        );
    }

    #[test]
    fn parses_serve_and_rejects_conflicts() {
        let cli = parse_args(&vec_s(&["rust.exe", "--serve", "5174"]));
        assert_eq!(
            cli,
            Ok(Cli {
                mode: Mode::Serve(5174),
                web_root: None,
                open_file: None,
            })
        );
        assert!(parse_args(&vec_s(&["rust.exe", "--browser", "--serve", "5174"])).is_err());
        assert!(parse_args(&vec_s(&["rust.exe", "--serve", "notaport"])).is_err());
    }
}
