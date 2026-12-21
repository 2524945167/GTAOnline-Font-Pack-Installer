#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use engine::kit::Locale;
use features::RootFileEntry;
use install::{
    DiskCache, IncrementalJournal, InstallerState, UpdateLayoutFile, import_gtakit, inspect_gtakit,
    journal_path, keep_rpf_cache, layout_path, recover_incremental, sync_root_files,
    write_incremental_journal,
};
use rage::{
    rpf::JournalSnapshot,
    zip::{CompressionMethod, ZipWriter},
};
use serde_json::json;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base = PathBuf::from(r"D:\AI-Outputs\_tmp\rust-p7");
        let dir = base.join(format!("unit-{label}-{}-{id}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn disk_cache_hit_miss_atomic_put_and_lru_prune() {
    let tmp = TempDir::new("cache");
    let cache = DiskCache::with_max_bytes(tmp.path().join("cache"), 250);
    let k1 = DiskCache::content_key(&[b"part-a", b"v1"]);
    let k2 = DiskCache::content_key(&[b"part-b", b"v1"]);
    let k3 = DiskCache::content_key(&[b"part-c", b"v1"]);
    assert_eq!(k1, DiskCache::content_key(&[b"part-a", b"v1"]));
    assert_ne!(k1, k2);

    assert!(cache.get(&k1).unwrap().is_none());
    cache.put(&k1, &[1u8; 100]).unwrap();
    thread::sleep(Duration::from_millis(20));
    cache.put(&k2, &[2u8; 100]).unwrap();
    thread::sleep(Duration::from_millis(20));
    // Touch k1 so k2 becomes the oldest entry.
    assert_eq!(cache.get(&k1).unwrap().unwrap(), vec![1u8; 100]);
    thread::sleep(Duration::from_millis(20));
    cache.put(&k3, &[3u8; 100]).unwrap();

    let stats = cache.prune().unwrap();
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 1);
    assert!(stats.bytes <= 250);
    assert!(cache.dir().join(&k1).is_file(), "recently touched k1 kept");
    assert!(cache.dir().join(&k3).is_file(), "newest k3 kept");
    assert!(!cache.dir().join(&k2).exists(), "oldest k2 pruned");
}

#[test]
fn root_files_deploy_keep_rollback_and_restore() {
    let tmp = TempDir::new("root");
    let (game, backup, src) = (
        tmp.path().join("game"),
        tmp.path().join("backup"),
        tmp.path().join("src"),
    );
    for d in [&game, &backup, &src] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(game.join("existing.ini"), b"orig-user-ini").unwrap();
    fs::write(src.join("existing.ini"), b"kit-ini-v1").unwrap();
    fs::write(src.join("keep.cfg"), b"kit-keep-default").unwrap();
    fs::write(src.join("nested.dll"), b"kit-dll").unwrap();
    let entries = sample_root_entries(&src);
    let mut state = InstallerState::default();
    sync_root_files(&game, &backup, &mut state, &entries).unwrap();
    assert_eq!(fs::read(game.join("existing.ini")).unwrap(), b"kit-ini-v1");
    assert_eq!(
        fs::read(backup.join("root/existing.ini")).unwrap(),
        b"orig-user-ini"
    );

    fs::write(game.join("sub/dir/keep.cfg"), b"user-custom-keep").unwrap();
    fs::write(src.join("keep.cfg"), b"kit-keep-v2").unwrap();
    sync_root_files(&game, &backup, &mut state, &entries).unwrap();
    assert_eq!(
        fs::read(game.join("sub/dir/keep.cfg")).unwrap(),
        b"user-custom-keep"
    );

    let bad = vec![
        entries[0].clone(),
        RootFileEntry {
            to: "new_only.txt".into(),
            from: src.join("nested.dll"),
            keep: false,
        },
        RootFileEntry {
            to: "missing_src.txt".into(),
            from: src.join("missing.bin"),
            keep: false,
        },
    ];
    assert!(sync_root_files(&game, &backup, &mut state, &bad).is_err());
    assert!(!game.join("new_only.txt").exists());

    sync_root_files(&game, &backup, &mut state, &[]).unwrap();
    assert_eq!(
        fs::read(game.join("existing.ini")).unwrap(),
        b"orig-user-ini"
    );
    assert!(!game.join("sub").exists(), "empty parent dirs pruned");
}

fn sample_root_entries(src: &Path) -> Vec<RootFileEntry> {
    vec![
        RootFileEntry {
            to: "existing.ini".into(),
            from: src.join("existing.ini"),
            keep: false,
        },
        RootFileEntry {
            to: "sub/dir/keep.cfg".into(),
            from: src.join("keep.cfg"),
            keep: true,
        },
        RootFileEntry {
            to: "sub/dir/nested.dll".into(),
            from: src.join("nested.dll"),
            keep: false,
        },
    ]
}

#[test]
fn journal_json_schema_and_crash_recovery_restore_exact_bytes() {
    let tmp = TempDir::new("journal");
    let backup = tmp.path().join("backup");
    let target = tmp.path().join("update.rpf");
    let cache = tmp.path().join("rpf.cache");

    let original_rpf: Vec<u8> = (0u8..=255).cycle().take(8192).collect();
    let original_cache = b"ORIGINAL-RPF-CACHE-PAYLOAD".to_vec();
    fs::write(&target, &original_rpf).unwrap();
    fs::write(&cache, &original_cache).unwrap();

    let snap = JournalSnapshot {
        size: original_rpf.len() as u64,
        head: original_rpf[..1024].to_vec(),
        atime_ms: 1_700_000_000_000.0,
        mtime_ms: 1_700_000_000_000.0,
    };
    write_incremental_journal(&backup, &target, &snap).unwrap();
    keep_rpf_cache(&backup, &cache).unwrap();
    fs::write(layout_path(&backup), b"{}").unwrap();

    let raw: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(journal_path(&backup)).unwrap()).unwrap();
    for key in ["target", "atimeMs", "mtimeMs", "head"] {
        assert!(raw.get(key).is_some());
    }
    assert!(raw.get("rpfCache").and_then(|v| v.get("copy")).is_some());
    let _: IncrementalJournal = serde_json::from_value(raw).unwrap();

    let mut corrupted = original_rpf.clone();
    corrupted[..512].fill(0xAA);
    corrupted.extend_from_slice(&[0x55; 2048]);
    fs::write(&target, &corrupted).unwrap();
    fs::write(&cache, b"CORRUPTED-CACHE").unwrap();

    assert!(recover_incremental(&backup).unwrap());
    assert_eq!(fs::read(&target).unwrap(), original_rpf);
    assert_eq!(fs::read(&cache).unwrap(), original_cache);
    assert!(!journal_path(&backup).exists() && !layout_path(&backup).exists());
    assert!(!recover_incremental(&backup).unwrap());

    let parsed: UpdateLayoutFile = serde_json::from_value(json!({
        "version": 1, "backup": "1:2:3:4", "size": 8192, "hdrLen": 1024, "tocSha": "deadbeef",
        "entries": { "x64\\data\\a.meta": [512, 128, "v512:128"] }, "stamp": "8192:1:2:3"
    }))
    .unwrap();
    assert_eq!(
        parsed.to_snapshot().entries["x64\\data\\a.meta"].offset,
        512
    );
}

#[test]
fn gtakit_inspect_import_replace_and_reject_corrupt_or_unsafe() {
    let tmp = TempDir::new("gtakit");
    let kits = tmp.path().join("kits");
    let pkg = tmp.path().join("sample.gtakit");
    build_sample_gtakit(&pkg, "sample-kit", 2, b"hello-payload");

    let preview = inspect_gtakit(&pkg, Some(&kits), Locale::ZhCn).unwrap();
    assert_eq!(preview.id, "sample-kit");
    assert_eq!(preview.version, 2);
    assert!(!preview.replaces_existing);

    let out = import_gtakit(&pkg, &kits, Locale::ZhCn, None).unwrap();
    assert!(!out.replaced);
    assert_eq!(out.destination, kits.join("sample-kit"));
    assert_eq!(
        fs::read(out.destination.join("data/payload.bin")).unwrap(),
        b"hello-payload"
    );

    // Re-import replaces existing directory in place even when folder name differs from id.
    let renamed = kits.join("custom-folder-name");
    fs::rename(&out.destination, &renamed).unwrap();
    build_sample_gtakit(&pkg, "sample-kit", 3, b"updated-payload");
    let out2 = import_gtakit(&pkg, &kits, Locale::ZhCn, None).unwrap();
    assert!(out2.replaced);
    assert_eq!(out2.destination, renamed);
    assert_eq!(
        fs::read(renamed.join("data/payload.bin")).unwrap(),
        b"updated-payload"
    );

    // Corrupt a payload byte inside the zip so CRC32 fails without touching existing kit.
    let mut zip_bytes = fs::read(&pkg).unwrap();
    let pos = zip_bytes
        .windows(b"updated-payload".len())
        .position(|w| w == b"updated-payload")
        .unwrap();
    zip_bytes[pos] ^= 0xFF;
    let corrupt_pkg = tmp.path().join("corrupt.gtakit");
    fs::write(&corrupt_pkg, &zip_bytes).unwrap();
    assert!(import_gtakit(&corrupt_pkg, &kits, Locale::ZhCn, None).is_err());
    assert_eq!(
        fs::read(renamed.join("data/payload.bin")).unwrap(),
        b"updated-payload"
    );
    assert!(!kits.join("custom-folder-name.importing").exists());

    // Reject path traversal and missing kit.json.
    let bad_zip = tmp.path().join("traversal.gtakit");
    write_raw_zip_with_name(&bad_zip, "../escape.txt");
    assert!(inspect_gtakit(&bad_zip, None, Locale::ZhCn).is_err());
}

fn build_sample_gtakit(path: &Path, id: &str, version: u64, payload: &[u8]) {
    let mut writer = ZipWriter::create(path).unwrap();
    let kit_json = serde_json::to_vec(&json!({
        "id": id,
        "name": { "zh-CN": "示例包" },
        "version": version,
        "config": {}
    }))
    .unwrap();
    writer
        .write_entry("kit.json", CompressionMethod::Deflate, &kit_json)
        .unwrap();
    writer
        .write_entry("data/payload.bin", CompressionMethod::Stored, payload)
        .unwrap();
    writer.finish().unwrap();
}

fn write_raw_zip_with_name(path: &Path, bad_name: &str) {
    // Build a minimal valid ZIP containing an entry with a traversal name to test rejection.
    let name = bad_name.as_bytes();
    let data = b"evil";
    let crc = ieee_crc32(data);
    let mut f = fs::File::create(path).unwrap();
    let mut lfh = Vec::new();
    lfh.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    lfh.extend_from_slice(&20u16.to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(&0u32.to_le_bytes());
    lfh.extend_from_slice(&crc.to_le_bytes());
    lfh.extend_from_slice(&(data.len() as u32).to_le_bytes());
    lfh.extend_from_slice(&(data.len() as u32).to_le_bytes());
    lfh.extend_from_slice(&(name.len() as u16).to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(name);
    lfh.extend_from_slice(data);
    let cd_offset = lfh.len() as u32;
    let mut cd = Vec::new();
    cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&crc.to_le_bytes());
    cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
    cd.extend_from_slice(&[0u8; 12]);
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(name);
    let mut eocd = Vec::new();
    eocd.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    eocd.extend_from_slice(&0u32.to_le_bytes());
    eocd.extend_from_slice(&1u16.to_le_bytes());
    eocd.extend_from_slice(&1u16.to_le_bytes());
    eocd.extend_from_slice(&(cd.len() as u32).to_le_bytes());
    eocd.extend_from_slice(&cd_offset.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    f.write_all(&lfh).unwrap();
    f.write_all(&cd).unwrap();
    f.write_all(&eocd).unwrap();
}

fn ieee_crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
