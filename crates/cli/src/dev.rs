use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

mod schema;

use devtools::{font, keys::KeySource, kit, release, rpf, traffic};

const USAGE: &str = "用法：
  rust-cli dev rpf extract <rpf> <输出目录> [--match <正则>]
  rust-cli dev rpf inspect <rpf> [--path <条目>]
  rust-cli dev rpf check <rpf>
  rust-cli dev rpf diff <a.rpf> <b.rpf>
  rust-cli dev rpf verify-cache <update.rpf> <rpf.cache> <原版 rpf.cache>
  rust-cli dev rpf ngfix <rpf> --out <新文件>
  rust-cli dev kit pack <套件目录> [--out <目录>]
  rust-cli dev kit schema --json | --md <输出文件>
  rust-cli dev kit verify <kits 目录> [--features <features.json>]
  rust-cli dev release <prepare|publish> --dir <发布目录> --version <版本> --out <目录> --key <PKCS#8 PEM>
    [--prev <update.json|none>] [--notes <json>] [--exclude a,b] [--tag <标签>] [--blob-base <URL>] [--no-readme] [--required]
    publish 另接受 [--zip <附加资产>]
  rust-cli dev icon --font <Sora 字体> --out <目录>
  rust-cli dev font render <gfx 文件或 归档.rpf/内部路径> --font <字体名> --text <文字> --out <png> [--scale <比例>]
  rust-cli dev traffic <catalog|appearance|dispatch|handling|weapons|all> --game <游戏目录> --vanilla <原版备份目录> --out <数据目录>
    [--liveries <JSON>] [--mounted-from <kit.json>] [--dispatch-rules <JSON>] [--keys <密钥目录>|--container <旧安装器>]
  rpf 和 font 可选 --keys <密钥目录> 或 --container <旧安装器>";

type CliResult<T = ()> = Result<T, String>;

pub(crate) fn run(args: &[String]) -> CliResult {
    if args.is_empty()
        || args
            .iter()
            .take_while(|s| s.as_str() != "--")
            .any(|s| matches!(s.as_str(), "--help" | "-h"))
    {
        println!("{USAGE}");
        return Ok(());
    }
    let [group, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    if group == "icon" {
        let opt = Options::parse(rest, 0, &["font", "out"])?;
        let files = call(devtools::icon(opt.path("font")?, opt.path("out")?))?;
        for file in files {
            println!("{}", file.display());
        }
        return Ok(());
    }
    let [command, rest @ ..] = rest else {
        return Err(USAGE.into());
    };
    match group.as_str() {
        "rpf" => run_rpf(command, rest),
        "kit" => run_kit(command, rest),
        "release" => run_release(command, rest),
        "traffic" => run_traffic(command, rest),
        "font" if command == "render" => run_font(rest),
        _ => Err(USAGE.into()),
    }
}

fn run_traffic(command: &str, rest: &[String]) -> CliResult {
    let command = match command {
        "catalog" => traffic::Command::Catalog,
        "appearance" => traffic::Command::Appearance,
        "dispatch" => traffic::Command::Dispatch,
        "handling" => traffic::Command::Handling,
        "weapons" => traffic::Command::Weapons,
        "all" => traffic::Command::All,
        _ => return Err(USAGE.into()),
    };
    let opt = Options::parse(
        rest,
        0,
        &[
            "game",
            "vanilla",
            "out",
            "liveries",
            "mounted-from",
            "dispatch-rules",
            "keys",
            "container",
        ],
    )?;
    let options = traffic::Options {
        game: opt.path("game")?,
        vanilla: opt.path("vanilla")?,
        out: opt.path("out")?,
        liveries: opt.get("liveries").map(Path::new),
        mounted_from: opt.get("mounted-from").map(Path::new),
        dispatch_rules: opt.get("dispatch-rules").map(Path::new),
    };
    call(traffic::generate(command, &options, &opt.keys()))
}

fn run_rpf(command: &str, rest: &[String]) -> CliResult {
    let (count, flags): (_, &[_]) = match command {
        "extract" => (2, &["match"]),
        "inspect" => (1, &["path"]),
        "check" => (1, &[]),
        "diff" => (2, &[]),
        "verify-cache" => (3, &[]),
        "ngfix" => (1, &["out"]),
        _ => return Err(USAGE.into()),
    };
    let opt = Options::parse(rest, count, &[flags, &["keys", "container"]].concat())?;
    let keys = opt.keys();
    let p = |i: usize| Path::new(opt.pos[i]);
    match command {
        "extract" => {
            let files = call(rpf::extract(
                &keys,
                p(0),
                p(1),
                opt.get("match").unwrap_or("."),
            ))?;
            println!("提取 {} 个文件 → {}", files.len(), p(1).display());
        }
        "inspect" => print!("{}", call(rpf::inspect(&keys, p(0), opt.get("path")))?),
        "check" => {
            let problems = call(rpf::check(&keys, p(0)))?;
            for item in &problems {
                println!("{item}");
            }
            println!("problems: {}", problems.len());
        }
        "diff" => {
            for item in call(rpf::diff(&keys, p(0), p(1)))? {
                println!("{item}");
            }
        }
        "verify-cache" => println!("{}", call(rpf::verify_cache(&keys, p(0), p(1), p(2)))?),
        "ngfix" => {
            let out = opt.path("out")?;
            let fixed = call(rpf::ngfix(&keys, p(0), out))?;
            println!("{}：{} 个归档已转为 NG", out.display(), fixed.len());
            for item in fixed {
                println!("  {item}");
            }
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn run_kit(command: &str, rest: &[String]) -> CliResult {
    match command {
        "schema" => return schema::run(rest),
        "pack" => {
            let opt = Options::parse(rest, 1, &["out"])?;
            let output = Path::new(opt.get("out").unwrap_or("."));
            println!(
                "{}",
                call(kit::pack(Path::new(opt.pos[0]), output))?.display()
            );
        }
        "verify" => {
            let opt = Options::parse(rest, 1, &["features"])?;
            let report = call(kit::verify(
                Path::new(opt.pos[0]),
                opt.get("features").map(Path::new),
            ))?;
            for problem in &report.problems {
                println!("{problem}");
            }
            println!(
                "套件 {}，问题 {}，冲突对 {}",
                report.kits,
                report.problems.len(),
                report.conflicts.len()
            );
            for conflict in report.conflicts {
                println!("{conflict}");
            }
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn run_release(command: &str, rest: &[String]) -> CliResult {
    let mut flags = vec![
        "dir",
        "version",
        "out",
        "key",
        "prev",
        "notes",
        "exclude",
        "tag",
        "blob-base",
        "no-readme",
        "required",
    ];
    if command == "publish" {
        flags.push("zip");
    } else if command != "prepare" {
        return Err(USAGE.into());
    }
    let opt = Options::parse(rest, 0, &flags)?;
    let options = release::Options {
        dir: opt.path("dir")?.to_owned(),
        version: opt.need("version")?.to_owned(),
        out: opt.path("out")?.to_owned(),
        key: opt.path("key")?.to_owned(),
        previous: opt.get("prev").map(str::to_owned),
        notes: opt.get("notes").map(PathBuf::from),
        exclude: opt
            .get("exclude")
            .into_iter()
            .flat_map(|s| s.split(','))
            .map(str::to_owned)
            .collect(),
        tag: opt.get("tag").map(str::to_owned),
        blob_base: opt.get("blob-base").map(str::to_owned),
        no_readme: opt.get("no-readme").is_some(),
        required: opt.get("required").is_some(),
    };
    let output = if command == "publish" {
        release::publish(&options, opt.get("zip").map(Path::new))
    } else {
        release::prepare(&options)
    };
    println!("{}", call(output)?);
    Ok(())
}

fn run_font(rest: &[String]) -> CliResult {
    let opt = Options::parse(
        rest,
        1,
        &["font", "text", "out", "scale", "keys", "container"],
    )?;
    let scale: f32 = opt
        .get("scale")
        .unwrap_or("0.26")
        .parse()
        .map_err(|_| "--scale 必须是数字")?;
    call(font::render(
        &opt.keys(),
        opt.pos[0],
        opt.need("font")?,
        opt.need("text")?,
        opt.path("out")?,
        scale,
    ))
}

fn call<T>(result: devtools::Result<T>) -> CliResult<T> {
    result.map_err(|err| err.to_string())
}

struct Options<'a> {
    pos: Vec<&'a str>,
    flags: BTreeMap<&'a str, &'a str>,
}

impl<'a> Options<'a> {
    fn parse(args: &'a [String], count: usize, allowed: &[&str]) -> CliResult<Self> {
        let mut out = Self {
            pos: Vec::new(),
            flags: BTreeMap::new(),
        };
        let mut items = args.iter().map(String::as_str).peekable();
        while let Some(item) = items.next() {
            if item == "--" {
                out.pos.extend(items);
                break;
            }
            let Some(key) = item.strip_prefix("--") else {
                out.pos.push(item);
                continue;
            };
            if !allowed.contains(&key) || out.flags.contains_key(key) {
                return Err(format!("未知或重复的选项：{item}"));
            }
            let value = if matches!(key, "no-readme" | "required") {
                ""
            } else {
                items
                    .next_if(|value| !value.starts_with("--") || key == "text")
                    .ok_or_else(|| format!("选项缺少值：{item}"))?
            };
            out.flags.insert(key, value);
        }
        if out.pos.len() != count {
            return Err(USAGE.into());
        }
        Ok(out)
    }

    fn get(&self, name: &str) -> Option<&'a str> {
        self.flags.get(name).copied()
    }

    fn need(&self, name: &str) -> CliResult<&'a str> {
        self.get(name).ok_or_else(|| format!("缺少 --{name}"))
    }

    fn path(&self, name: &str) -> CliResult<&'a Path> {
        self.need(name).map(Path::new)
    }

    fn keys(&self) -> KeySource {
        KeySource {
            directory: self.get("keys").map(PathBuf::from),
            container: self.get("container").map(PathBuf::from),
        }
    }
}
