use std::{env, fs, path::Path, process::Command};

use proc_macro2::Span;
use syn::visit::{self, Visit};

use crate::{deps, oracle::is_reparse_point};

pub fn run(root: &Path) -> Result<(), String> {
    println!("> workspace 依赖方向检查");
    deps::check(root)?;
    build_web(root)?;
    for args in [
        &["fmt", "--all", "--check"][..],
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        &["test", "--workspace"],
    ] {
        println!("> cargo {}", args.join(" "));
        let status = Command::new(env!("CARGO"))
            .args(args)
            .current_dir(root)
            .status()
            .map_err(|error| format!("无法启动 Cargo\n{error}"))?;
        if !status.success() {
            return Err(format!("cargo {} 失败（{status}）", args.join(" ")));
        }
    }
    println!("> Rust 源码规模检查");
    let warnings = scan(root, root)?;
    println!("规模检查完成，共 {warnings} 条警告。");
    Ok(())
}

/// The window embeds `crates/app/web/dist`, so it must exist before Cargo compiles the app.
fn build_web(root: &Path) -> Result<(), String> {
    println!("> 前端类型检查和构建");
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let status = Command::new(npm)
        .args(["run", "build"])
        .current_dir(root.join("crates/app/web"))
        .status()
        .map_err(|error| format!("无法启动 npm\n{error}"))?;
    if !status.success() {
        return Err(format!("前端构建失败（{status}）"));
    }
    Ok(())
}

fn scan(root: &Path, directory: &Path) -> Result<usize, String> {
    let entries = fs::read_dir(directory)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|error| format!("无法读取 {}\n{error}", directory.display()))?;
    let mut paths: Vec<_> = entries.into_iter().map(|entry| entry.path()).collect();
    paths.sort();
    let mut warnings = 0;
    for path in paths {
        if matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some(".git" | "target" | ".cargo-home" | "node_modules")
        ) {
            continue;
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("无法读取 {}\n{error}", path.display()))?;
        if is_reparse_point(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            warnings += scan(root, &path)?;
        } else if metadata.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            warnings += scan_file(root, &path)?;
        }
    }
    Ok(warnings)
}

fn scan_file(root: &Path, path: &Path) -> Result<usize, String> {
    let source = fs::read_to_string(path)
        .map_err(|error| format!("无法读取 {}\n{error}", path.display()))?;
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut visitor = Functions {
        path: relative,
        warnings: 0,
    };
    let lines = source.lines().count();
    if lines > 400 {
        eprintln!(
            "警告 {}:1 文件有 {lines} 行，上限 400 行。",
            relative.display()
        );
        visitor.warnings += 1;
    }
    let syntax = syn::parse_file(&source)
        .map_err(|error| format!("无法解析 {}\n{error}", relative.display()))?;
    visitor.visit_file(&syntax);
    Ok(visitor.warnings)
}

struct Functions<'a> {
    path: &'a Path,
    warnings: usize,
}

impl Functions<'_> {
    fn measure(&mut self, signature: &syn::Signature, body: &syn::Block, start: Span) {
        let first = start.start().line;
        let last = body.brace_token.span.close().end().line;
        let lines = last - first + 1;
        if lines > 60 {
            eprintln!(
                "警告 {}:{first} 函数 {} 有 {lines} 行，上限 60 行。",
                self.path.display(),
                signature.ident
            );
            self.warnings += 1;
        }
    }
}

impl<'ast> Visit<'ast> for Functions<'_> {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.measure(&node.sig, &node.block, node.sig.fn_token.span);
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.measure(&node.sig, &node.block, node.sig.fn_token.span);
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if let Some(body) = &node.default {
            self.measure(&node.sig, body, node.sig.fn_token.span);
        }
        visit::visit_trait_item_fn(self, node);
    }
}
