use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey, pkcs8::DecodePrivateKey};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use update::{Manifest, ManifestFile};

use super::{Options, absent, gh, gh_error};
use crate::{Result, invalid, walk_files};

pub(super) struct Prepared {
    pub manifest: Manifest,
    pub new_blobs: Vec<String>,
}

pub fn prepare(options: &Options) -> Result<String> {
    let prepared = generate(options)?;
    Ok(summary(options, &prepared))
}

pub(super) fn generate(options: &Options) -> Result<Prepared> {
    if !update::is_valid_version(&options.version) {
        return Err(invalid("版本号必须有 2 到 4 段数字"));
    }
    let key = SigningKey::read_pkcs8_pem_file(&options.key)
        .map_err(|err| invalid(format!("读取 Ed25519 PKCS#8 PEM 失败：{err}")))?;
    let notes = options
        .notes
        .as_ref()
        .map(fs::read)
        .transpose()?
        .map_or_else(
            || Ok(serde_json::json!({})),
            |bytes| serde_json::from_slice(&bytes),
        )?;
    let prev = previous(options.previous.as_deref())?;
    let (manifest, fresh) = build_manifest(options, &notes, prev.as_ref())?;
    let body = encode(&manifest, notes)?;
    update::parse_and_validate_manifest(&body, true)?;
    let signature = STANDARD.encode(key.sign(&body).to_bytes()) + "\n";
    let public = update::encode_spki_public_key(key.verifying_key().as_bytes());
    update::verify_manifest_signature(&body, &signature, &public)?;
    write_output(options, &body, &signature, &fresh)?;
    let prepared = Prepared {
        manifest,
        new_blobs: fresh.iter().map(|file| file.sha256.clone()).collect(),
    };
    Ok(prepared)
}

fn previous(previous: Option<&str>) -> Result<Option<Manifest>> {
    match previous {
        Some("none") => Ok(None),
        Some(path) => Ok(Some(serde_json::from_slice(&fs::read(path)?)?)),
        None => {
            let result = gh(&[
                "release",
                "download",
                "--pattern",
                "update.json",
                "--output",
                "-",
            ])?;
            if result.status.success() {
                Ok(Some(serde_json::from_slice(&result.stdout)?))
            } else if absent(&result) {
                Ok(None)
            } else {
                Err(gh_error(&result))
            }
        }
    }
}

fn timestamp() -> String {
    let now = OffsetDateTime::now_utc();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
        now.millisecond(),
    )
}

fn build_manifest(
    options: &Options,
    notes: &Value,
    prev: Option<&Manifest>,
) -> Result<(Manifest, Vec<ManifestFile>)> {
    let tag = options
        .tag
        .clone()
        .unwrap_or_else(|| format!("v{}", options.version));
    let blob_base = options.blob_base.clone().unwrap_or_else(|| {
        format!(
            "https://github.com/{}/releases/download/{tag}/",
            update::DEFAULT_REPO
        )
    });
    let blob_base = format!("{}/", blob_base.strip_suffix('/').unwrap_or(&blob_base));
    let (files, fresh) = scan(options, prev, &blob_base)?;
    if files.iter().filter(|file| file.is_exe()).count() != 1 {
        return Err(invalid("发布目录根位置必须恰好有一个 EXE"));
    }
    let remove = removals(&files, prev);
    Ok((
        Manifest {
            app: "RECODE".into(),
            version: options.version.clone(),
            tag: Some(tag),
            date: Some(timestamp()),
            required: options.required,
            notes: serde_json::from_value(notes.clone())?,
            files,
            remove,
        },
        fresh,
    ))
}

fn scan(
    options: &Options,
    prev: Option<&Manifest>,
    blob_base: &str,
) -> Result<(Vec<ManifestFile>, Vec<ManifestFile>)> {
    let known: BTreeMap<_, _> = prev
        .into_iter()
        .flat_map(|p| &p.files)
        .map(|file| (&file.sha256, &file.url))
        .collect();
    let exclude: Vec<_> = options
        .exclude
        .iter()
        .map(|s| s.trim().replace('\\', "/"))
        .map(|s| s.strip_suffix('/').unwrap_or(&s).to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    let mut files = Vec::new();
    let mut hashes = BTreeSet::new();
    let mut fresh = Vec::new();
    for path in walk_files(&options.dir, &|path| {
        skip(path, &exclude, options.no_readme)
    })? {
        let source = options.dir.join(&path);
        let sha256 = update::sha256_file(&source)?;
        let url = known
            .get(&sha256)
            .map_or_else(|| format!("{blob_base}{sha256}"), |url| (*url).clone());
        let root_exe = !path.contains('/')
            && Path::new(&path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
        let file = ManifestFile {
            path,
            sha256,
            size: source.metadata()?.len(),
            url,
            role: root_exe.then(|| "exe".into()),
        };
        if !known.contains_key(&file.sha256) && hashes.insert(file.sha256.clone()) {
            fresh.push(file.clone());
        }
        files.push(file);
    }
    Ok((files, fresh))
}

fn skip(path: &str, exclude: &[String], no_readme: bool) -> bool {
    exclude.iter().any(|scope| {
        path == scope
            || path
                .strip_prefix(scope)
                .is_some_and(|tail| tail.starts_with('/'))
    }) || path
        .split('/')
        .any(|part| matches!(part, "backup" | ".update" | "_removed"))
        || path == install::LICENSE_FILE
        || path.ends_with("/.imported")
        || path.ends_with(".recode-old")
        || path.ends_with(".part")
        || no_readme && path == "使用说明.txt"
}

fn removals(files: &[ManifestFile], previous: Option<&Manifest>) -> Vec<String> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    let live: BTreeSet<_> = files.iter().map(|file| &file.path).collect();
    let mut seen = BTreeSet::new();
    previous
        .remove
        .iter()
        .chain(previous.files.iter().map(|f| &f.path))
        .filter(|path| {
            seen.insert(*path)
                && !live.contains(path)
                && !previous
                    .files
                    .iter()
                    .find(|file| &file.path == *path)
                    .is_some_and(|file| file.role.as_ref().is_some_and(|role| !role.is_empty()))
        })
        .cloned()
        .collect()
}

fn encode(manifest: &Manifest, notes: Value) -> Result<Vec<u8>> {
    let mut value = serde_json::to_value(manifest)?;
    value["notes"] = notes;
    if let Some(files) = value["files"].as_array_mut() {
        for file in files {
            if let Some(object) = file.as_object_mut()
                && object.get("role").is_some_and(Value::is_null)
            {
                object.shift_remove("role");
            }
        }
    }
    let mut body = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(
        &mut body,
        serde_json::ser::PrettyFormatter::with_indent(b" "),
    );
    value.serialize(&mut serializer)?;
    body.push(b'\n');
    Ok(body)
}

fn write_output(
    options: &Options,
    body: &[u8],
    signature: &str,
    blobs: &[ManifestFile],
) -> Result<()> {
    let parent = options
        .out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let next = staging.path().join("next");
    let next_blobs = next.join("blobs");
    fs::create_dir_all(&next_blobs)?;
    for file in blobs {
        let copied = next_blobs.join(&file.sha256);
        fs::copy(options.dir.join(&file.path), &copied)?;
        if update::sha256_file(&copied)? != file.sha256 {
            return Err(invalid(format!("复制时源文件发生变化：{}", file.path)));
        }
    }
    fs::write(next.join("update.json"), body)?;
    fs::write(next.join("update.sig"), signature)?;
    if !options.out.exists() {
        fs::rename(next, &options.out)?;
        return Ok(());
    }
    validate_output(options)?;
    let backup = staging.path().join("previous");
    fs::rename(&options.out, &backup)?;
    if let Err(err) = fs::rename(&next, &options.out) {
        if let Err(restore) = fs::rename(&backup, &options.out) {
            return Err(invalid(format!(
                "发布输出替换失败：{err}；恢复失败：{restore}；备份位于 {}",
                staging.keep().display()
            )));
        }
        return Err(err.into());
    }
    Ok(())
}

fn validate_output(options: &Options) -> Result<()> {
    let out = options.out.canonicalize()?;
    if options.dir.canonicalize()?.starts_with(&out)
        || options.key.canonicalize()?.starts_with(&out)
    {
        return Err(invalid("发布输出目录包含输入目录或签名密钥"));
    }
    for entry in fs::read_dir(&out)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        match entry.file_name().to_str() {
            Some("update.json" | "update.sig" | "notes.md") if kind.is_file() => {}
            Some("blobs") if kind.is_dir() => {
                for blob in fs::read_dir(entry.path())? {
                    let blob = blob?;
                    if !blob.file_type()?.is_file()
                        || !blob
                            .file_name()
                            .to_str()
                            .is_some_and(update::is_valid_sha256)
                    {
                        return Err(invalid("blobs 目录含有非发布资产"));
                    }
                }
            }
            _ => return Err(invalid("输出目录含有非发布资产")),
        }
    }
    Ok(())
}

fn summary(options: &Options, prepared: &Prepared) -> String {
    let files = &prepared.manifest.files;
    let bytes: u64 = files.iter().map(|file| file.size).sum();
    format!(
        "{}：{} 个文件，{} 字节，{} 个新增 blob，{} 个删除路径。输出 {}",
        prepared.manifest.version,
        files.len(),
        bytes,
        prepared.new_blobs.len(),
        prepared.manifest.remove.len(),
        options.out.display()
    )
}
