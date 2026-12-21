//! In-place incremental append writer and layout snapshot types for RPF7 archives.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    time::UNIX_EPOCH,
};

use crate::rpf::{AppendReadback, verify::open_append_target};

use super::{
    Archive, EntryIdentity, Error,
    plan::{self, Plan},
};
use crate::{
    io::le32,
    rpf::{
        BLOCK, latin1,
        verify::{hex_lower, sha256_hex},
    },
};

/// Top-level entry location and content identity recorded for incremental reuse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopEntryLayout {
    pub offset: u64,
    pub length: u64,
    pub identity: String,
}

/// Snapshot of a written top-level RPF7 archive needed for subsequent incremental updates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveSnapshot {
    pub size: u64,
    pub hdr_len: usize,
    pub toc_sha: String,
    pub entries: BTreeMap<String, TopEntryLayout>,
}

/// Pre-write header snapshot handed to the caller's journal callback before mutating the target file.
#[derive(Clone, Debug)]
pub struct JournalSnapshot {
    pub size: u64,
    pub head: Vec<u8>,
    pub atime_ms: f64,
    pub mtime_ms: f64,
}

/// Optional deterministic fault-injection points for crash-recovery testing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrashPoint {
    AfterAppend,
    MidHeader,
}

/// Result of attempting an in-place incremental append on an existing archive.
#[derive(Debug)]
pub enum AppendOutcome {
    Appended {
        snapshot: ArchiveSnapshot,
        readback: AppendReadback,
        appended_entries: usize,
        appended_bytes: u64,
        reused_entries: usize,
        wasted_bytes: u64,
    },
    Fallback {
        reason: String,
    },
}

/// Pre-computed archive write plan supporting both full rewrite and in-place incremental append.
pub struct WritePlan<'a> {
    pub(super) archive: &'a Archive,
    pub(super) plan: Plan<'a>,
}

impl WritePlan<'_> {
    /// Writes the full archive to a new file at `destination` and returns its top-level snapshot.
    pub fn write_full(&self, destination: &Path) -> Result<ArchiveSnapshot, Error> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        let result = (|| {
            let mut writer = BufWriter::with_capacity(8 * 1024 * 1024, file);
            let mut scratch = vec![0; 1024 * 1024];
            self.plan
                .write(&self.archive.source, &mut writer, &mut scratch)?;
            writer.flush()?;
            Ok(self.full_snapshot())
        })();
        if result.is_err() {
            let _ = fs::remove_file(destination);
        }
        result
    }

    /// Attempts an in-place incremental append on `target`, reusing unchanged top-level entries.
    /// Returns `AppendOutcome::Fallback` without modifying `target` whenever preconditions fail.
    pub fn append_in_place<F>(
        &self,
        target: &Path,
        load_previous: impl FnOnce() -> Result<ArchiveSnapshot, String>,
        waste_limit: f64,
        crash: Option<CrashPoint>,
        persist_journal: F,
    ) -> Result<AppendOutcome, Error>
    where
        F: FnOnce(&JournalSnapshot) -> Result<(), String>,
    {
        if self.plan.has_last {
            return Ok(fallback("entries must be stored last"));
        }
        let mut file = match open_append_target(target) {
            Ok(f) => f,
            Err(err) => return Ok(fallback(&err.to_string())),
        };
        let prev = match load_previous() {
            Ok(prev) => prev,
            Err(reason) => return Ok(fallback(&reason)),
        };
        let meta = file.metadata()?;
        let size = meta.len();
        if size != prev.size || !size.is_multiple_of(BLOCK) {
            return Ok(fallback("size differs from the last install"));
        }
        if let Some(reason) = verify_existing_header(&mut file, &prev)? {
            return Ok(fallback(reason));
        }
        let Some(inc) = self.plan_incremental(size, &prev, waste_limit)? else {
            return Ok(fallback("incremental limits exceeded"));
        };
        let previous = match AppendReadback::capture(&file, size, self.archive) {
            Ok(previous) => previous,
            Err(err) => return Ok(fallback(&err.to_string())),
        };
        let span = inc.hdr_toc.len().max(prev.hdr_len);
        let journal = read_journal_snapshot(&mut file, &meta, size, span)?;
        persist_journal(&journal).map_err(Error::Format)?;

        let appended_bytes = self.write_appended_parts(&mut file, &inc.appended, inc.end)?;
        if crash == Some(CrashPoint::AfterAppend) {
            return Err(Error::Format("模拟中断：after-append".into()));
        }
        write_new_header(&mut file, &inc.hdr_toc, span, crash)?;
        Ok(self.build_append_outcome(inc, appended_bytes, previous, file))
    }

    fn build_append_outcome(
        &self,
        inc: IncrementalPlan,
        appended_bytes: u64,
        previous: Archive,
        file: File,
    ) -> AppendOutcome {
        let snapshot = ArchiveSnapshot {
            size: inc.end,
            hdr_len: inc.hdr_toc.len(),
            toc_sha: sha256_hex(&inc.hdr_toc),
            entries: inc.entries,
        };
        AppendOutcome::Appended {
            readback: AppendReadback::new(previous, file, snapshot.toc_sha.clone()),
            snapshot,
            appended_entries: inc.appended.len(),
            appended_bytes,
            reused_entries: inc.reused,
            wasted_bytes: inc.end.saturating_sub(self.plan.size),
        }
    }

    fn plan_incremental(
        &self,
        size: u64,
        prev: &ArchiveSnapshot,
        waste_limit: f64,
    ) -> Result<Option<IncrementalPlan>, Error> {
        let mut toc = self.plan.plain_toc.clone();
        let mut cur = IncrementalCursor {
            end: size,
            first_reused: u64::MAX,
            ..Default::default()
        };
        for (i, part) in self.plan.parts.iter().enumerate() {
            let key = part.path.replace('/', "\\");
            let len = part.data.len();
            let id = part_id(&part.data);
            let at = cur.place(&key, len, &id, i, prev);
            if at / BLOCK >= 0x80_0000 {
                return Ok(None);
            }
            patch_toc_block(&mut toc, part.index, at)?;
            cur.entries.insert(
                key,
                TopEntryLayout {
                    offset: at,
                    length: len,
                    identity: id,
                },
            );
        }
        if cur.end / BLOCK > 0x80_0000 || (cur.end as f64) > (self.plan.size as f64) * waste_limit {
            return Ok(None);
        }
        self.archive
            .keys()?
            .encrypt(&mut toc, &latin1(&self.archive.root().name)?, cur.end)?;
        let mut hdr_toc = Vec::with_capacity(16 + toc.len());
        hdr_toc.extend_from_slice(&self.plan.head[..16]);
        hdr_toc.extend_from_slice(&toc);
        if (hdr_toc.len() as u64) > cur.first_reused {
            return Ok(None);
        }
        Ok(Some(IncrementalPlan {
            hdr_toc,
            end: cur.end,
            entries: cur.entries,
            appended: cur.appended,
            reused: cur.reused,
        }))
    }

    fn write_appended_parts(
        &self,
        file: &mut File,
        appended: &[(usize, u64)],
        end: u64,
    ) -> Result<u64, Error> {
        let mut scratch = vec![0u8; 4 * 1024 * 1024];
        let mut total_bytes = 0u64;
        for &(part_idx, at) in appended {
            let part = &self.plan.parts[part_idx];
            file.seek(SeekFrom::Start(at))?;
            part.data.write(&self.archive.source, file, &mut scratch)?;
            total_bytes += part.data.len();
        }
        file.set_len(end)?;
        file.sync_all()?;
        Ok(total_bytes)
    }

    fn full_snapshot(&self) -> ArchiveSnapshot {
        let mut entries = BTreeMap::new();
        for part in &self.plan.parts {
            entries.insert(
                part.path.replace('/', "\\"),
                TopEntryLayout {
                    offset: part.at,
                    length: part.data.len(),
                    identity: part_id(&part.data),
                },
            );
        }
        ArchiveSnapshot {
            size: self.plan.size,
            hdr_len: self.plan.head.len(),
            toc_sha: sha256_hex(&self.plan.head),
            entries,
        }
    }
}

struct IncrementalPlan {
    hdr_toc: Vec<u8>,
    end: u64,
    entries: BTreeMap<String, TopEntryLayout>,
    appended: Vec<(usize, u64)>,
    reused: usize,
}

fn read_journal_snapshot(
    file: &mut File,
    meta: &fs::Metadata,
    size: u64,
    span: usize,
) -> Result<JournalSnapshot, Error> {
    let mut old_head = vec![0u8; span];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut old_head)?;
    Ok(JournalSnapshot {
        size,
        head: old_head,
        atime_ms: system_time_ms(meta.accessed().ok()),
        mtime_ms: system_time_ms(meta.modified().ok()),
    })
}

#[derive(Default)]
struct IncrementalCursor {
    end: u64,
    first_reused: u64,
    reused: usize,
    entries: BTreeMap<String, TopEntryLayout>,
    appended: Vec<(usize, u64)>,
}

impl IncrementalCursor {
    fn place(&mut self, key: &str, len: u64, id: &str, idx: usize, prev: &ArchiveSnapshot) -> u64 {
        if len > 0
            && let Some(old) = prev.entries.get(key)
            && old.offset >= prev.hdr_len as u64
            && old.offset.is_multiple_of(BLOCK)
            && old
                .offset
                .checked_add(len)
                .is_some_and(|end| end <= prev.size)
            && old.length == len
            && old.identity == id
        {
            self.first_reused = self.first_reused.min(old.offset);
            self.reused += 1;
            return old.offset;
        }
        let start = self.end;
        if len > 0 {
            self.appended.push((idx, start));
        }
        self.end = (self.end + len).next_multiple_of(BLOCK);
        start
    }
}

fn patch_toc_block(toc: &mut [u8], index: usize, at: u64) -> Result<(), Error> {
    let rec_off = index * 16;
    let raw = u64::from_le_bytes(
        toc[rec_off..rec_off + 8]
            .try_into()
            .map_err(|_| Error::Format("TOC 记录长度无效".into()))?,
    );
    let updated = (raw & 0x8000_00ff_ffff_ffff) | ((at / BLOCK) << 40);
    toc[rec_off..rec_off + 8].copy_from_slice(&updated.to_le_bytes());
    Ok(())
}

fn verify_existing_header(
    file: &mut File,
    prev: &ArchiveSnapshot,
) -> Result<Option<&'static str>, Error> {
    let mut head16 = [0u8; 16];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head16)?;
    let old_hdr_len = 16usize + (le32(&head16[4..]) as usize) * 16 + (le32(&head16[8..]) as usize);
    if old_hdr_len != prev.hdr_len {
        return Ok(Some("TOC size differs from the last install"));
    }
    let mut old_toc = vec![0u8; old_hdr_len];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut old_toc)?;
    if sha256_hex(&old_toc) != prev.toc_sha {
        return Ok(Some("TOC differs from the last install"));
    }
    Ok(None)
}

fn write_new_header(
    file: &mut File,
    hdr_toc: &[u8],
    span: usize,
    crash: Option<CrashPoint>,
) -> Result<(), Error> {
    let mut header = vec![0u8; span];
    header[..hdr_toc.len()].copy_from_slice(hdr_toc);
    if crash == Some(CrashPoint::MidHeader) {
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header[..header.len() / 2])?;
        file.sync_all()?;
        return Err(Error::Format("模拟中断：mid-header".into()));
    }
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&header)?;
    file.sync_all()?;
    Ok(())
}

fn part_id(data: &plan::Data<'_>) -> String {
    match data.identity() {
        EntryIdentity::Original { offset } => format!("v{offset}:{}", data.len()),
        EntryIdentity::Rebuilt(digest) => format!("h{}", hex_lower(&digest)),
    }
}

fn system_time_ms(time: Option<std::time::SystemTime>) -> f64 {
    time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

fn fallback(reason: &str) -> AppendOutcome {
    AppendOutcome::Fallback {
        reason: reason.to_owned(),
    }
}
