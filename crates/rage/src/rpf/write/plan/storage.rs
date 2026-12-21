use std::{
    io::{self, Write},
    sync::Arc,
};

use sha2::{Digest, Sha256};

use super::{Archive, ArchiveNode, BlobCache, Change, Data, EntryKind, Error, latin1, tree};
use crate::{
    io::le32,
    rpf::{
        ESCAPE, Encryption,
        write::{NewEntry, Storage, write_escape_length},
    },
};

pub(super) fn store_change<'a>(
    archive: &Archive,
    node: &ArchiveNode,
    item: &tree::Item<'_>,
    change: &'a Change,
    cache: Option<&dyn BlobCache>,
) -> Result<(EntryKind, Data<'a>), Error> {
    let name = &item.name;
    let nested = name.to_ascii_lowercase().ends_with(".rpf");
    match change {
        Change::Put(NewEntry::Stored(entry)) => Ok((entry.kind, Data::Stored(entry))),
        Change::Edit(_) | Change::Put(NewEntry::Binary { .. }) if nested => {
            Err(Error::Format(format!("{name} 需使用整包替换或编辑子条目")))
        }
        Change::Edit(bytes) => match tree::original_kind(node, item) {
            Some(EntryKind::Binary {
                packed, encrypted, ..
            }) => store_binary(
                archive,
                name,
                bytes,
                Storage {
                    compressed: packed != 0,
                    encrypted,
                },
                cache,
            ),
            Some(EntryKind::Resource { .. }) if bytes.len() >= 16 && &bytes[..4] == b"RSC7" => {
                store_resource(bytes, le32(&bytes[8..]), le32(&bytes[12..]))
            }
            _ => Err(Error::Format(format!("编辑载荷类型与 {name} 不匹配"))),
        },
        Change::Put(NewEntry::Binary { bytes, storage }) => {
            store_binary(archive, name, bytes, *storage, cache)
        }
        Change::Put(NewEntry::Resource {
            bytes,
            system,
            graphics,
        }) if !nested => store_resource(bytes, *system, *graphics),
        Change::Put(NewEntry::Archive(bytes)) if nested => store_archive(archive, name, bytes),
        _ => Err(Error::Format(format!("替换载荷类型与 {name} 不匹配"))),
    }
}

fn store_archive<'a>(
    archive: &Archive,
    name: &str,
    bytes: &'a Arc<[u8]>,
) -> Result<(EntryKind, Data<'a>), Error> {
    let checked = Archive::from_bytes(Arc::clone(bytes), name, archive.keys.clone())?;
    if checked
        .archives()
        .any(|node| node.encryption != Encryption::Ng)
    {
        return Err(Error::Format(format!("整包替换须使用 NG：{name}")));
    }
    let size = u32::try_from(bytes.len()).map_err(|_| Error::Limit(name.into()))?;
    Ok((
        EntryKind::Binary {
            packed: 0,
            size,
            encrypted: 0,
        },
        Data::Archive(bytes),
    ))
}

fn store_binary<'a>(
    archive: &Archive,
    name: &str,
    bytes: &[u8],
    storage: Storage,
    cache: Option<&dyn BlobCache>,
) -> Result<(EntryKind, Data<'a>), Error> {
    let size = u32::try_from(bytes.len()).map_err(|_| Error::Limit(name.into()))?;
    let cache_key = (bytes.len() >= 8192 && (storage.compressed || storage.encrypted != 0))
        .then(|| cache.map(|_| binary_cache_key(name, storage, bytes)))
        .flatten();
    if let (Some(c), Some(key)) = (cache, &cache_key)
        && let Some(hit) = load_cached_binary(c, key, size)
    {
        return Ok(hit);
    }
    let mut encrypted = storage.encrypted;
    let deflated = if storage.compressed {
        deflate_fitting(bytes, ESCAPE as usize)?
    } else {
        None
    };
    let (mut data, packed) = match deflated {
        Some(data) => {
            let packed = data.len() as u32;
            (data, packed)
        }
        None => {
            if storage.compressed {
                encrypted = 0;
            }
            (bytes.to_vec(), 0)
        }
    };
    if encrypted != 0 {
        archive
            .keys()?
            .encrypt(&mut data, &latin1(name)?, u64::from(size))?;
    }
    if let (Some(c), Some(key)) = (cache, &cache_key) {
        save_cached_binary(c, key, packed, encrypted, &data);
    }
    Ok((
        EntryKind::Binary {
            packed,
            size,
            encrypted,
        },
        Data::Bytes(data),
    ))
}

fn load_cached_binary<'a>(
    cache: &dyn BlobCache,
    key: &str,
    size: u32,
) -> Option<(EntryKind, Data<'a>)> {
    let hit = cache.get(key)?;
    if hit.len() < 8 {
        return None;
    }
    Some((
        EntryKind::Binary {
            packed: le32(&hit[0..4]),
            size,
            encrypted: le32(&hit[4..8]),
        },
        Data::Bytes(hit[8..].to_vec()),
    ))
}

fn save_cached_binary(cache: &dyn BlobCache, key: &str, packed: u32, encrypted: u32, data: &[u8]) {
    let mut blob = Vec::with_capacity(8 + data.len());
    blob.extend_from_slice(&packed.to_le_bytes());
    blob.extend_from_slice(&encrypted.to_le_bytes());
    blob.extend_from_slice(data);
    cache.put(key, &blob);
}

fn binary_cache_key(name: &str, storage: Storage, bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b"sf-v1\0");
    h.update(name.as_bytes());
    h.update([0, u8::from(storage.compressed)]);
    h.update(storage.encrypted.to_le_bytes());
    h.update((bytes.len() as u64).to_le_bytes());
    h.update(bytes);
    let digest: [u8; 32] = h.finalize().into();
    let mut out = String::with_capacity(67);
    out.push_str("sf-");
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn store_resource<'a>(
    bytes: &[u8],
    system: u32,
    graphics: u32,
) -> Result<(EntryKind, Data<'a>), Error> {
    if bytes.len() < 16 {
        return Err(Error::Format("资源头长度不足 16 字节".into()));
    }
    let length = u32::try_from(bytes.len()).map_err(|_| Error::Limit("RSC7 载荷".into()))?;
    let mut data = bytes.to_vec();
    if length >= ESCAPE {
        write_escape_length(&mut data, length);
    }
    Ok((
        EntryKind::Resource {
            packed: length.min(ESCAPE),
            system,
            graphics,
        },
        Data::Bytes(data),
    ))
}

// Once the emitted deflate stream exceeds the TOC field, it cannot fit at EOF.
fn deflate_fitting(bytes: &[u8], limit: usize) -> Result<Option<Vec<u8>>, Error> {
    let mut encoder = flate2::write::DeflateEncoder::new(
        LimitedOutput {
            bytes: Vec::new(),
            limit,
        },
        flate2::Compression::best(),
    );
    match encoder.write_all(bytes).and_then(|()| encoder.finish()) {
        Ok(output) => Ok(Some(output.bytes)),
        Err(err) if err.kind() == io::ErrorKind::FileTooLarge => Ok(None),
        Err(err) => Err(err.into()),
    }
}

struct LimitedOutput {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for LimitedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.bytes.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limited_deflate_keeps_fitting_stream_byte_identical() -> Result<(), Error> {
        let bytes = b"abc".repeat(24_000);
        let expected = crate::rpf::write::deflate(&bytes)?;
        assert_eq!(deflate_fitting(&bytes, expected.len() - 1)?, None);
        assert_eq!(deflate_fitting(&bytes, expected.len())?, Some(expected));
        Ok(())
    }
}
