use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use engine::{
    baseline::FileIdentity,
    vfs::{game_archives, split_game_path},
};
use rage::{
    crypto::NgKeys,
    rpf::{self, Archive, EntryKind, EntryRef},
};
use serde::{Deserialize, Serialize};

use super::Result;

#[derive(Clone, Serialize, Deserialize)]
pub struct GameEntry {
    pub path: String,
    pub size: u64,
    pub archive: String,
}

#[derive(Serialize)]
pub struct GameFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub size: u64,
    pub binary: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    game: PathBuf,
    stamps: BTreeMap<String, String>,
    entries: BTreeMap<String, Vec<GameEntry>>,
    #[serde(default)]
    unreadable: BTreeMap<String, String>,
}

static INDEX: Mutex<Option<(PathBuf, Index)>> = Mutex::new(None);

pub fn game_search(
    home: &Path,
    game: &Path,
    keys: &Arc<NgKeys>,
    query: &str,
    limit: usize,
) -> Result<Vec<GameEntry>> {
    let query = query.replace('\\', "/").to_lowercase();
    let cache = home.join("cache/studio-game-index.json");
    let game = game.canonicalize()?;
    let paths = game_archives(&game)?;
    let stamps = paths
        .iter()
        .map(|(name, path)| {
            Ok((
                name.clone(),
                FileIdentity::from_path(path)?
                    .ok_or("游戏归档已移除")?
                    .to_stamp_string(),
            ))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut guard = INDEX
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.as_ref().is_none_or(|(path, _)| path != &cache) {
        let saved = fs::read(&cache)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok());
        *guard = Some((cache.clone(), saved.unwrap_or_default()));
    }
    let (_, index) = guard.as_mut().ok_or("游戏索引未初始化")?;
    if index.game != game || index.stamps != stamps {
        refresh_index(index, game, &paths, stamps, keys);
        crate::write_json_durably(&cache, index, false)?;
    }
    if index.entries.is_empty()
        && let Some((name, error)) = index.unreadable.first_key_value()
    {
        return Err(format!("归档无法建立索引：{name}：{error}").into());
    }
    Ok(index
        .entries
        .values()
        .flatten()
        .filter(|entry| entry.path.contains(&query))
        .take(limit)
        .cloned()
        .collect())
}

fn refresh_index(
    index: &mut Index,
    game: PathBuf,
    paths: &BTreeMap<String, PathBuf>,
    stamps: BTreeMap<String, String>,
    keys: &Arc<NgKeys>,
) {
    if index.game != game {
        *index = Index {
            game,
            ..Index::default()
        };
    }
    let unchanged =
        |name: &String| stamps.get(name) == index.stamps.get(name) && paths.contains_key(name);
    index.entries.retain(|name, _| unchanged(name));
    index.unreadable.retain(|name, _| unchanged(name));
    for (name, path) in paths
        .iter()
        .filter(|(name, _)| {
            !index.entries.contains_key(*name) && !index.unreadable.contains_key(*name)
        })
        .collect::<Vec<_>>()
    {
        let archive = match Archive::open(path, Arc::clone(keys)) {
            Ok(archive) => archive,
            Err(error) => {
                index.unreadable.insert(name.clone(), error.to_string());
                continue;
            }
        };
        let entries = archive
            .entries()
            .filter(|entry| !matches!(entry.entry().kind(), EntryKind::Directory { .. }))
            .map(|entry| GameEntry {
                path: format!("{name}/{}", entry.entry().path()),
                size: entry_size(entry),
                archive: name.clone(),
            })
            .collect();
        index.entries.insert(name.clone(), entries);
    }
    index.stamps = stamps;
}

pub fn game_read(game: &Path, keys: &Arc<NgKeys>, path: &str, max_bytes: u64) -> Result<GameFile> {
    with_entry(game, keys, path, |entry| {
        let size = entry_size(entry);
        if matches!(entry.entry().kind(), EntryKind::Resource { .. }) {
            return Ok(GameFile {
                text: None,
                size,
                binary: true,
            });
        }
        let limit = max_bytes.min(usize::MAX as u64) as usize;
        let sample = limit.max(4096);
        let truncated = size > sample as u64;
        let raw = if truncated {
            entry.read_prefix(sample)?
        } else {
            entry.read()?
        };
        let text = decode_text(&raw, truncated).map(|mut text| {
            text.truncate(text.floor_char_boundary(limit));
            text
        });
        Ok(GameFile {
            binary: text.is_none(),
            text,
            size,
        })
    })
}

impl super::Studio<'_> {
    pub fn extract(
        &self,
        id: &str,
        game: &Path,
        keys: &Arc<NgKeys>,
        path: &str,
        to: Option<&str>,
    ) -> Result<String> {
        with_entry(game, keys, path, |entry| {
            let bytes = entry.read()?;
            let added = self.add_data(
                id,
                to.unwrap_or(entry.entry().name()),
                &mut bytes.as_slice(),
            )?;
            Ok(format!("kit:{added}"))
        })
    }
}

fn with_entry<T>(
    game: &Path,
    keys: &Arc<NgKeys>,
    path: &str,
    read: impl FnOnce(EntryRef<'_>) -> Result<T>,
) -> Result<T> {
    let path = rpf::normalize_path(path)?;
    let (outer, inner) = split_game_path(&path).ok_or("需要归档及其中的文件路径")?;
    let mut file = crate::transaction::root::join_safe_rel(game, outer)?;
    if matches!(outer, "update.rpf" | "update2.rpf") && !file.is_file() {
        file = game.join("update").join(outer);
    }
    let archive = Archive::open_filtered(
        file,
        outer.rsplit('/').next().unwrap_or(outer),
        Arc::clone(keys),
        |nested| {
            inner == nested
                || inner
                    .strip_prefix(nested)
                    .is_some_and(|rest| rest.starts_with('/'))
        },
    )?;
    let entry = archive
        .find(inner)
        .filter(|e| !matches!(e.entry().kind(), EntryKind::Directory { .. }))
        .ok_or_else(|| format!("游戏归档条目不存在：{path}"))?;
    read(entry)
}

fn entry_size(entry: EntryRef<'_>) -> u64 {
    match entry.entry().kind() {
        EntryKind::Binary { size, .. } => u64::from(size),
        _ => entry.entry().stored_len(),
    }
}

fn decode_text(raw: &[u8], truncated: bool) -> Option<String> {
    let text = if let Some(payload) = raw
        .strip_prefix(&[0xff, 0xfe])
        .or_else(|| raw.strip_prefix(&[0xfe, 0xff]))
    {
        let (units, rest) = payload.as_chunks::<2>();
        if !rest.is_empty() && !truncated {
            return None;
        }
        let unicode: Vec<_> = units
            .iter()
            .map(|value| {
                if raw[0] == 0xff {
                    u16::from_le_bytes(*value)
                } else {
                    u16::from_be_bytes(*value)
                }
            })
            .collect();
        let complete = if truncated
            && unicode
                .last()
                .is_some_and(|unit| (0xd800..=0xdbff).contains(unit))
        {
            &unicode[..unicode.len() - 1]
        } else {
            unicode.as_slice()
        };
        String::from_utf16(complete).ok()?
    } else {
        let prefix = match std::str::from_utf8(raw) {
            Ok(text) => text,
            Err(error) if truncated && error.error_len().is_none() => {
                std::str::from_utf8(&raw[..error.valid_up_to()]).ok()?
            }
            Err(_) => return None,
        };
        prefix.trim_start_matches('\u{feff}').to_owned()
    };
    text.chars()
        .all(|ch| !ch.is_control() || matches!(ch, '\r' | '\n' | '\t'))
        .then_some(text)
}
