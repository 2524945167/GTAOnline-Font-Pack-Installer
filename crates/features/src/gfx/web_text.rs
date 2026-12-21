mod scripts;
mod text;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::Arc,
};

use engine::ops::{Ctx, Error, Op, Phase, Result};
use indexmap::IndexMap;
use rage::{
    gfx::{Movie, Tag},
    rpf::{Archive, EntryKind},
};
use serde::Deserialize;

use super::Imports;

pub(super) struct WebText;
const OVERLAY: &str = "update.rpf/x64/patch/data/cdimages/scaleform_web.rpf";
type Movies = IndexMap<String, IndexMap<String, Translation>>;

#[derive(Deserialize, schemars::JsonSchema)]
struct Translation {
    kind: String,
    html: Option<bool>,
    zh: Vec<String>,
}

impl Op for WebText {
    const NAME: &'static str = "webText";
    const SUMMARY: &'static str = "用组件提供的文本资料翻译游戏网页";
    const EXAMPLE: &'static str = r#"["kit:data/web-text.json"]"#;
    const PHASE: Phase = Phase::WebText;
    type Config = Vec<PathBuf>;

    fn apply(files: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let mut work = IndexMap::<String, Vec<(String, Translation)>>::new();
        for path in files {
            let bytes = cx.kit_file(path)?;
            let movies: Movies =
                serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                    .map_err(|error| invalid(&format!("{}: {error}", path.display())))?;
            for (name, entries) in movies {
                let name = name.to_ascii_lowercase();
                if !name.ends_with(".gfx")
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                {
                    return Err(invalid("电影文件名有误"));
                }
                work.entry(name).or_default().extend(entries);
            }
        }
        work.retain(|_, entries| !entries.is_empty());
        let mut missing = BTreeSet::new();
        for name in work.keys() {
            if !cx.has_original(&format!("{OVERLAY}/{name}"))? {
                missing.insert(name.clone());
            }
        }
        let (donors, storage) = if missing.is_empty() {
            (BTreeMap::new(), None)
        } else {
            (
                read_donors(cx, missing)?,
                Some(cx.binary_template(OVERLAY, ".gfx")?),
            )
        };
        for (name, entries) in work {
            let path = format!("{OVERLAY}/{name}");
            if let Some(bytes) = donors.get(&name) {
                let data = patch(bytes, &name, entries)?;
                cx.stage_binary(
                    &path,
                    data,
                    storage.ok_or_else(|| invalid("缺少 GFX 存储模板"))?,
                )?;
            } else {
                let data = patch(&cx.read(&path)?, &name, entries)?;
                cx.edit(&path, data)?;
            }
        }
        Ok(())
    }
}

fn read_donors(
    cx: &Ctx<'_, '_>,
    mut missing: BTreeSet<String>,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let game = cx.game_dir().ok_or_else(|| invalid("缺少游戏目录"))?;
    let keys = cx.keys()?;
    let file_error = |source| Error::File {
        path: game.display().to_string(),
        source,
    };
    let mut files = Vec::new();
    for file in fs::read_dir(game).map_err(file_error)? {
        let file = file.map_err(file_error)?;
        let name = file.file_name().to_string_lossy().to_ascii_lowercase();
        if let [b'x', b'6', b'4', b'a'..=b'z', b'.', b'r', b'p', b'f'] = name.as_bytes()
            && !file.file_type().map_err(file_error)?.is_dir()
        {
            files.push(file.path());
        }
    }
    files.sort();
    let mut found = BTreeMap::new();
    for file in files {
        let archive = Archive::open(&file, Arc::clone(&keys))?;
        let mut resolved = Vec::new();
        for name in &missing {
            if let Some(entry) = archive.find(&format!("data/cdimages/scaleform_web.rpf/{name}"))
                && matches!(entry.entry().kind(), EntryKind::Binary { .. })
            {
                found.insert(name.clone(), entry.read()?);
                resolved.push(name.clone());
            }
        }
        for name in resolved {
            missing.remove(&name);
        }
        if missing.is_empty() {
            break;
        }
    }
    if !missing.is_empty() {
        return Err(invalid(&format!("在更新层和游戏归档中找不到 {missing:?}")));
    }
    Ok(found)
}

fn patch(bytes: &[u8], name: &str, entries: Vec<(String, Translation)>) -> Result<Vec<u8>> {
    let mut movie = Movie::parse(bytes)?;
    let (font, import) = font_import(&movie)?;
    let fields: BTreeMap<_, _> = movie
        .tags
        .iter()
        .enumerate()
        .filter(|(_, tag)| matches!(tag.code, 11 | 33 | 37))
        .filter_map(|(i, tag)| {
            tag.character_id()
                .map(|id| (format!("{}:{id}", tag.code), i))
        })
        .collect();
    let mut edits = BTreeMap::new();
    let mut requests = Vec::new();
    for (key, entry) in entries {
        if entry.zh.iter().any(|part| part.contains('\0')) {
            return Err(invalid(&format!("{name} {key}: 文本包含 NUL")));
        }
        if entry.kind == "as2" {
            requests.push((key, entry));
            continue;
        }
        let (i, tag) = translate_field(&movie, &fields, &key, &entry, font)
            .map_err(|error| invalid(&format!("{name} {key}: {error}")))?;
        edits.insert(i, tag);
    }
    for id in scripts::translate(&mut movie, name, requests)? {
        let i = *fields
            .get(&format!("37:{id}"))
            .ok_or_else(|| invalid(&format!("缺少已审核字段 {id}")))?;
        if let std::collections::btree_map::Entry::Vacant(entry) = edits.entry(i) {
            let body = &movie.tags[i].body;
            let changed = text::rebind(body, font)?;
            if changed != *body {
                entry.insert(Tag::new(37, changed));
            }
        }
    }
    let index = edits
        .first_key_value()
        .map_or(movie.tags.len(), |(&i, _)| i);
    for (i, tag) in edits {
        movie.tags[i] = tag;
    }
    if let Some(import) = import {
        movie.tags.insert(index, import);
    }
    Ok(movie.encode_with(false)?)
}

fn translate_field(
    movie: &Movie,
    fields: &BTreeMap<String, usize>,
    key: &str,
    entry: &Translation,
    font: u16,
) -> Result<(usize, Tag)> {
    let i = *fields
        .get(key)
        .ok_or_else(|| invalid("找不到指定类型的文本角色"))?;
    let tag = &movie.tags[i];
    let bytes = match (tag.code, entry.kind.as_str()) {
        (37, "edittext") => text::edit(&tag.body, entry, font)?,
        (11 | 33, "definetext") => text::static_to_edit(tag, entry, font)?,
        _ => return Err(invalid("文本类型与标签不符")),
    };
    Ok((i, Tag::new(37, bytes)))
}

fn font_import(movie: &Movie) -> Result<(u16, Option<Tag>)> {
    let mut used = BTreeSet::new();
    for tag in &movie.tags {
        if let Some(id) = tag.character_id() {
            used.insert(id);
        }
        if matches!(tag.code, 57 | 71) {
            let imports = Imports::parse(tag)?;
            for (id, name) in imports.items {
                if tag.code == 71
                    && imports.url.eq_ignore_ascii_case(b"gfxfontlib.swf")
                    && name == b"$Font2"
                {
                    return Ok((id, None));
                }
                used.insert(id);
            }
        }
    }
    let id = (1..=u16::MAX)
        .find(|id| !used.contains(id))
        .ok_or_else(|| invalid("没有可用的 $Font2 角色 ID"))?;
    Ok((
        id,
        Some(Imports::single(b"gfxfontlib.swf".to_vec(), vec![1, 0], id, b"$Font2").tag()?),
    ))
}

fn invalid(message: &str) -> Error {
    Error::Invalid(format!("webText: {message}"))
}
