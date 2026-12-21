use std::{path::PathBuf, sync::Arc};

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::{
    rpf::{Archive, Encryption},
    text,
};
use regex::Regex;
use serde::Deserialize;

const CONTENT_XML: &str = "update.rpf/content.xml";

pub struct Mounts;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct MountSpec {
    /// 挂载后的归档路径，例如 update.rpf/x64/example.rpf。
    path: String,
    /// 提供挂载内容的组件 RPF 文件。加密的 RPF 改名后打不开，文件名要和 path 最后一段一致。
    from: PathBuf,
    /// 照着哪个原版归档设置压缩和挂载方式，从 x64 往下写，例如 patch/data/cdimages/scaleform_minimap.rpf。
    like: String,
    #[serde(default)]
    /// 要从源归档中取出的内部归档路径。
    inner: Option<String>,
    #[serde(default)]
    /// 预留的条目过滤表达式。当前版本要求留空。
    keep: Option<String>,
    #[serde(default)]
    /// 为真时把归档内容排在最后写入。
    last: bool,
}

impl Op for Mounts {
    const NAME: &'static str = "mounts";
    const SUMMARY: &'static str = "注册并挂载组件提供的归档";
    const EXAMPLE: &'static str = r#"[{"path":"update.rpf/x64/patch/data/cdimages/minimap.rpf","from":"kit:data/minimap.rpf","like":"patch/data/cdimages/scaleform_minimap.rpf"}]"#;
    const PHASE: Phase = Phase::Mounts;
    type Config = Vec<MountSpec>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cfg.is_empty() {
            return Ok(());
        }
        let mut content = text::latin1(&cx.read(CONTENT_XML)?);
        let keys = cx.keys()?;
        for spec in cfg {
            let (root_name, rel_path, target_name) = parse_mount_path(&spec.path)?;
            let bytes = load_mount_archive(spec, &target_name, &keys, cx)?;
            register_in_content_xml(&mut content, &spec.like, &root_name, &rel_path)?;
            if spec.last {
                cx.stage_last(&spec.path, bytes)?;
            } else {
                cx.stage(&spec.path, bytes)?;
            }
        }
        cx.edit(CONTENT_XML, text::encode_latin1(&content))
    }
}

fn parse_mount_path(path: &str) -> Result<(String, String, String)> {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    if parts.len() < 3 {
        return Err(Error::Invalid(format!(
            "mounts：{path} 仅支持 update.rpf/x64/... 或 update2.rpf/x64/..."
        )));
    }
    let root = parts[0].to_ascii_lowercase();
    let root_name = match root.as_str() {
        "update.rpf" | "update" => "update",
        "update2.rpf" | "update2" => "update2",
        _ => {
            return Err(Error::Invalid(format!(
                "mounts：{path} 仅支持 update.rpf/x64/... 或 update2.rpf/x64/..."
            )));
        }
    };
    if !parts[1].eq_ignore_ascii_case("x64") {
        return Err(Error::Invalid(format!(
            "mounts：{path} 仅支持 update.rpf/x64/... 或 update2.rpf/x64/..."
        )));
    }
    let rel = parts[2..].join("/");
    let target = parts.last().copied().unwrap_or("").to_owned();
    Ok((root_name.to_owned(), rel, target))
}

fn load_mount_archive(
    spec: &MountSpec,
    target_name: &str,
    keys: &Arc<rage::crypto::NgKeys>,
    cx: &Ctx<'_, '_>,
) -> Result<Vec<u8>> {
    if spec.keep.is_some() {
        return Err(Error::Invalid(format!(
            "mounts：{} 使用了暂未支持的 keep 过滤重打包",
            spec.path
        )));
    }
    let bytes = if let Some(inner) = &spec.inner {
        let donor = Archive::open(&spec.from, Arc::clone(keys))?;
        let found = donor.find(inner).ok_or_else(|| {
            Error::Invalid(format!(
                "mounts：在 {} 中找不到子归档 {inner}",
                spec.from.display()
            ))
        })?;
        found.read_stored()?
    } else {
        cx.kit_file(&spec.from)?
    };
    let check = Archive::from_bytes(Arc::from(bytes.as_slice()), target_name, Arc::clone(keys))
        .map_err(|err| {
            Error::Invalid(format!(
                "mounts：{} 无法按目标名 {target_name} 校验为有效 NG 归档：{err}",
                spec.from.display()
            ))
        })?;
    if check
        .archives()
        .any(|node| node.encryption() != Encryption::Ng)
    {
        return Err(Error::Invalid(format!(
            "mounts：{} 包含非 NG 加密归档，需预先重打包为 NG",
            spec.from.display()
        )));
    }
    Ok(bytes)
}

fn register_in_content_xml(
    content: &mut String,
    like: &str,
    root_name: &str,
    rel_path: &str,
) -> Result<()> {
    let like_ref = format!("update:/%PLATFORM%/{like}");
    let mount_ref = format!("{root_name}:/%PLATFORM%/{rel_path}");
    let escaped = regex::escape(&like_ref);
    let data_re = Regex::new(&format!(
        r"(?s)[ \t]*<Item>\s*<filename>{escaped}</filename>.*?</Item>\r?\n"
    ))
    .map_err(|err| Error::Invalid(format!("mounts 正则无效：{err}")))?;
    let enable_re = Regex::new(&format!(r"[ \t]*<Item>{escaped}</Item>\r?\n"))
        .map_err(|err| Error::Invalid(format!("mounts 正则无效：{err}")))?;

    let Some(data_hit) = data_re.find(content) else {
        return Err(Error::Invalid(format!(
            "content.xml 中找不到挂载模板：{like_ref}"
        )));
    };
    let data_block = data_hit.as_str().to_owned();
    let data_insert = format!(
        "{data_block}{}",
        data_block.replacen(&like_ref, &mount_ref, 1)
    );
    content.replace_range(data_hit.range(), &data_insert);

    let Some(enable_hit) = enable_re.find(content) else {
        return Err(Error::Invalid(format!(
            "content.xml 中找不到挂载启用项：{like_ref}"
        )));
    };
    let enable_block = enable_hit.as_str().to_owned();
    let enable_insert = format!(
        "{enable_block}{}",
        enable_block.replacen(&like_ref, &mount_ref, 1)
    );
    content.replace_range(enable_hit.range(), &enable_insert);
    Ok(())
}
