//! RPF7 indexing, positional reads, full rewrites and structural readback.

mod compare;
mod entry_read;
mod overlay;
mod parse;
mod toc;
mod verify;
mod write;

use std::{collections::BTreeMap, fs::File, io, path::Path, sync::Arc};

use crate::{crypto::NgKeys, io::read_exact_at};

pub use compare::{EntryComparison, compare_entries};
pub use overlay::{EntryProvenance, OverlayReport, StoredEntry};
pub use verify::{AppendReadback, Verification, verify, verify_append};
pub use write::{
    AppendOutcome, ArchiveSnapshot, BlobCache, ChangeSet, CrashPoint, EntryIdentity, EntryLayout,
    JournalSnapshot, Layout, NewEntry, Storage, TopEntryLayout, WriteOptions, WritePlan,
};

const MAGIC: u32 = 0x5250_4637;
const BLOCK: u64 = 512;
const ESCAPE: u32 = 0xff_ffff;
const DIR: u32 = 0x7fff_ff00;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("RPF 文件操作失败：{0}")]
    Io(#[from] io::Error),
    #[error("RPF 加密失败：{0}")]
    Crypto(#[from] crate::crypto::Error),
    #[error("RPF 无效：{0}")]
    Format(String),
    #[error("RPF 加密类型不受支持：0x{0:08x}")]
    Encryption(u32),
    #[error("读取或写入 NG 需要密钥")]
    MissingKeys,
    #[error("RPF 条目不存在：{0}")]
    Missing(String),
    #[error("RPF 写入超出格式限制：{0}")]
    Limit(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Encryption {
    None = 0,
    Open = 0x4e45_504f,
    Ng = 0x0fef_ffff,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind {
    Directory {
        first: u32,
        count: u32,
    },
    Binary {
        packed: u32,
        size: u32,
        encrypted: u32,
    },
    Resource {
        packed: u32,
        system: u32,
        graphics: u32,
    },
}

pub struct Entry {
    name: String,
    path: String,
    local: String,
    block: u32,
    length: u64,
    kind: EntryKind,
}

impl Entry {
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Normalized path relative to the outer archive, including inner archive names.
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn kind(&self) -> EntryKind {
        self.kind
    }
    pub fn block(&self) -> u32 {
        self.block
    }
    pub fn stored_len(&self) -> u64 {
        self.length
    }

    fn is_dir(&self) -> bool {
        matches!(self.kind, EntryKind::Directory { .. })
    }

    fn is_archive(&self) -> bool {
        matches!(self.kind, EntryKind::Binary { .. })
            && self.name.to_ascii_lowercase().ends_with(".rpf")
    }
}

#[derive(Clone)]
enum Source {
    File(Arc<File>),
    Bytes(Arc<[u8]>),
}

impl Source {
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<(), Error> {
        match self {
            Self::File(file) => read_exact_at(file, offset, buffer)?,
            Self::Bytes(bytes) => {
                let offset = usize::try_from(offset)
                    .map_err(|_| io::Error::from(io::ErrorKind::UnexpectedEof))?;
                let data = bytes
                    .get(offset..offset.saturating_add(buffer.len()))
                    .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
                buffer.copy_from_slice(data);
            }
        }
        Ok(())
    }

    fn bytes(&self, offset: u64, length: usize) -> Result<Vec<u8>, Error> {
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(length)
            .map_err(|_| Error::Limit(format!("{length} 字节缓冲区")))?;
        buffer.resize(length, 0);
        self.read_at(offset, &mut buffer)?;
        Ok(buffer)
    }
}

pub struct Archive {
    source: Source,
    keys: Option<Arc<NgKeys>>,
    nodes: Vec<ArchiveNode>,
    index: BTreeMap<String, (usize, usize)>,
}

pub struct ArchiveNode {
    name: String,
    path: String,
    base: u64,
    size: u64,
    encryption: Encryption,
    header_toc: Vec<u8>,
    entries: Vec<Entry>,
    children: BTreeMap<usize, usize>,
}

impl ArchiveNode {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn encryption(&self) -> Encryption {
        self.encryption
    }
    pub fn header_toc(&self) -> &[u8] {
        &self.header_toc
    }
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }
    pub fn size(&self) -> u64 {
        self.size
    }
}

#[derive(Clone, Copy)]
pub struct EntryRef<'a> {
    archive: &'a Archive,
    node: usize,
    index: usize,
}

impl Archive {
    pub fn open(
        path: impl AsRef<Path>,
        keys: impl Into<Option<Arc<NgKeys>>>,
    ) -> Result<Self, Error> {
        let path = path.as_ref();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Error::Format(format!("无效归档文件名：{}", path.display())))?;
        Self::open_named(path, name, keys)
    }

    pub fn open_named(
        path: impl AsRef<Path>,
        name: &str,
        keys: impl Into<Option<Arc<NgKeys>>>,
    ) -> Result<Self, Error> {
        Self::open_filtered(path, name, keys, |_| true)
    }

    /// Indexes the root and only descends into nested archives accepted by the predicate.
    pub fn open_filtered(
        path: impl AsRef<Path>,
        name: &str,
        keys: impl Into<Option<Arc<NgKeys>>>,
        descend: impl Fn(&str) -> bool,
    ) -> Result<Self, Error> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Self::load(
            Source::File(Arc::new(file)),
            size,
            name,
            keys.into(),
            &descend,
        )
    }

    pub fn from_bytes(
        bytes: Arc<[u8]>,
        name: &str,
        keys: impl Into<Option<Arc<NgKeys>>>,
    ) -> Result<Self, Error> {
        let size = bytes.len() as u64;
        Self::load(Source::Bytes(bytes), size, name, keys.into(), &|_| true)
    }

    fn load(
        source: Source,
        size: u64,
        name: &str,
        keys: Option<Arc<NgKeys>>,
        descend: &impl Fn(&str) -> bool,
    ) -> Result<Self, Error> {
        let mut archive = Self {
            source,
            keys,
            nodes: Vec::new(),
            index: BTreeMap::new(),
        };
        archive.load_node(0, size, name, "", 0, descend)?;
        Ok(archive)
    }

    pub fn root(&self) -> &ArchiveNode {
        &self.nodes[0]
    }
    pub fn archives(&self) -> impl Iterator<Item = &ArchiveNode> {
        self.nodes.iter()
    }

    pub fn direct_children(&self) -> impl Iterator<Item = &ArchiveNode> {
        self.root()
            .children
            .values()
            .map(|&index| &self.nodes[index])
    }

    pub fn entries(&self) -> impl Iterator<Item = EntryRef<'_>> {
        self.index.values().map(|&(node, index)| EntryRef {
            archive: self,
            node,
            index,
        })
    }

    /// Entries directly owned by this archive node, in TOC order.
    pub fn entries_in<'a>(&'a self, path: &str) -> impl Iterator<Item = EntryRef<'a>> {
        let node = if path.is_empty() {
            Some(0)
        } else {
            self.index
                .get(path)
                .and_then(|&(node, index)| self.nodes[node].children.get(&index).copied())
        };
        node.into_iter().flat_map(move |node| {
            (1..self.nodes[node].entries.len()).map(move |index| EntryRef {
                archive: self,
                node,
                index,
            })
        })
    }

    pub fn find(&self, path: &str) -> Option<EntryRef<'_>> {
        let path = self.normalize(path).ok()?;
        self.index.get(&path).map(|&(node, index)| EntryRef {
            archive: self,
            node,
            index,
        })
    }

    pub fn file_count(&self) -> usize {
        self.entries()
            .filter(|entry| !entry.entry().is_dir())
            .count()
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, Error> {
        self.find(path)
            .ok_or_else(|| Error::Missing(path.into()))?
            .read()
    }

    fn keys(&self) -> Result<&NgKeys, Error> {
        self.keys.as_deref().ok_or(Error::MissingKeys)
    }

    fn normalize(&self, path: &str) -> Result<String, Error> {
        let path = normalize_path(path)?;
        let root = self.root().name.to_lowercase();
        if let Some(relative) = path
            .strip_prefix(&root)
            .and_then(|tail| tail.strip_prefix('/'))
        {
            return Ok(relative.to_owned());
        }
        Ok(path)
    }
}

pub fn normalize_path(path: &str) -> Result<String, Error> {
    let normalized = path.replace('\\', "/").to_lowercase();
    if normalized.is_empty()
        || normalized.contains('\0')
        || normalized
            .split('/')
            .any(|part| part.is_empty() || matches!(part, "." | ".."))
    {
        return Err(Error::Format(format!("无效归档路径：{path}")));
    }
    Ok(normalized)
}

pub(crate) fn latin1(value: &str) -> Result<Vec<u8>, Error> {
    value
        .chars()
        .map(|ch| {
            u8::try_from(u32::from(ch))
                .map_err(|_| Error::Format(format!("RPF 名称超出 Latin-1：{value}")))
        })
        .collect()
}
