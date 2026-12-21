use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::{Options, absent, gh, gh_error, prepare::generate};
use crate::{Result, invalid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Draft {
    is_draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}

pub fn publish(options: &Options, zip: Option<&Path>) -> Result<String> {
    // Every installer updates itself on start, so a release whose program reports another version
    // would update again and again.
    if options.version != update::DEFAULT_VERSION {
        return Err(invalid(format!(
            "程序版本是 {}，不能发布为 {}",
            update::DEFAULT_VERSION,
            options.version
        )));
    }
    let prepared = generate(options)?;
    let manifest = prepared.manifest;
    let tag = manifest
        .tag
        .as_deref()
        .ok_or_else(|| invalid("发布标签缺失"))?;
    let notes_path = options.out.join("notes.md");
    let notes = |locale| {
        manifest
            .notes
            .get(locale)
            .into_iter()
            .flatten()
            .map(|s| format!("- {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    fs::write(
        &notes_path,
        format!("{}\n\n{}\n", notes("zh_CN"), notes("en")),
    )?;
    let mut assets: Vec<PathBuf> = prepared
        .new_blobs
        .iter()
        .map(|hash| options.out.join("blobs").join(hash))
        .collect();
    assets.extend(zip.map(Path::to_owned));
    assets.extend([
        options.out.join("update.json"),
        options.out.join("update.sig"),
    ]);
    prepare_draft(tag, &options.version, &notes_path)?;
    upload(tag, &assets)?;
    run(&["release", "edit", tag, "--draft=false", "--latest"])?;
    Ok(format!(
        "已发布 https://github.com/{}/releases/tag/{tag}",
        update::DEFAULT_REPO
    ))
}

fn prepare_draft(tag: &str, version: &str, notes_path: &Path) -> Result<()> {
    let title = format!("Rust {version}");
    let notes_file = argument(notes_path)?;
    match view(tag)? {
        Some(draft) if !draft.is_draft => return Err(invalid(format!("{tag} 已发布"))),
        Some(_) => run(&[
            "release",
            "edit",
            tag,
            "--title",
            &title,
            "--notes-file",
            notes_file,
        ])?,
        None => run(&[
            "release",
            "create",
            tag,
            "--title",
            &title,
            "--notes-file",
            notes_file,
            "--draft",
        ])?,
    }
    Ok(())
}

fn upload(tag: &str, assets: &[PathBuf]) -> Result<()> {
    let have = sizes(tag)?;
    for path in assets {
        let name = filename(path)?;
        if !matches!(name, "update.json" | "update.sig")
            && have.get(name) == Some(&path.metadata()?.len())
        {
            continue;
        }
        let args = ["release", "upload", tag, argument(path)?, "--clobber"];
        if !(0..3).any(|_| run(&args).is_ok()) {
            return Err(invalid(format!(
                "上传 {name} 三次均失败，可重新运行命令继续"
            )));
        }
    }
    let remote = sizes(tag)?;
    for path in assets {
        let name = filename(path)?;
        if remote.get(name) != Some(&path.metadata()?.len()) {
            return Err(invalid(format!(
                "GitHub 资产大小不符：{name}，可重新运行命令继续"
            )));
        }
    }
    Ok(())
}

fn view(tag: &str) -> Result<Option<Draft>> {
    let output = gh(&["release", "view", tag, "--json", "isDraft,assets"])?;
    if output.status.success() {
        Ok(Some(serde_json::from_slice(&output.stdout)?))
    } else if absent(&output) {
        Ok(None)
    } else {
        Err(gh_error(&output))
    }
}

fn sizes(tag: &str) -> Result<BTreeMap<String, u64>> {
    let draft = view(tag)?
        .filter(|release| release.is_draft)
        .ok_or_else(|| invalid(format!("找不到发布草稿：{tag}")))?;
    Ok(draft
        .assets
        .into_iter()
        .map(|item| (item.name, item.size))
        .collect())
}

fn run(args: &[&str]) -> Result<()> {
    let output = gh(args)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(gh_error(&output))
    }
}

fn argument(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| invalid("gh 路径不是有效的 Unicode"))
}

fn filename(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| invalid("资产文件名无效"))
}
