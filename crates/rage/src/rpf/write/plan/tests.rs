use super::*;
use crate::{
    crypto::test_keys,
    rpf::{self, ESCAPE, NewEntry, Storage, WriteOptions},
};

fn empty(name: &str) -> Archive {
    let mut toc = vec![0; 32];
    toc[4..8].copy_from_slice(&DIR.to_le_bytes());
    toc[8..12].copy_from_slice(&1u32.to_le_bytes());
    let bytes = [MAGIC, 1, 16, Encryption::Open as u32]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .chain(toc)
        .collect::<Vec<_>>();
    Archive::from_bytes(bytes.into(), name, Arc::new(test_keys())).expect("empty OPEN archive")
}

fn rewrite(source: &Archive, changes: &ChangeSet) -> Arc<[u8]> {
    let plan = build(source, changes, WriteOptions::default(), None).expect("plan");
    let mut bytes = Vec::new();
    plan.write(&source.source, &mut bytes, &mut [0; 512])
        .expect("write plan");
    bytes.into()
}

#[test]
fn physical_block_guard_applies_to_start() {
    let mut record = [0; 16];
    let kind = EntryKind::Binary {
        packed: 0,
        size: 4096,
        encrypted: 0,
    };
    assert_eq!(
        encode_entry(&mut record, 0, (1 << 32) - BLOCK, kind),
        Some((1 << 23) - 1)
    );
    assert_eq!(encode_entry(&mut record, 0, 1 << 32, kind), None);
}

#[test]
fn resource_with_explicit_flags_preserves_the_stored_header() -> Result<(), Error> {
    let source = empty("lights.rpf");
    let mut bytes = b"\x00\x01\x02\x03resourcehdr!".to_vec();
    bytes.extend_from_slice(&rpf::write::deflate(b"light data")?);
    let mut changes = ChangeSet::default();
    changes.put(
        "lamp.ydr",
        NewEntry::Resource {
            bytes: bytes.clone(),
            system: 0x0800_0000,
            graphics: 0,
        },
    )?;
    let rewritten = source.rewrite_to_bytes(&changes, WriteOptions::default())?;
    let archive = Archive::from_bytes(rewritten.into(), "lights.rpf", source.keys.clone())?;
    let entry = archive.find("lamp.ydr").expect("rewritten resource");
    assert_eq!(entry.read_stored()?, bytes);
    assert_eq!(entry.read_logical()?, b"light data");
    Ok(())
}

#[test]
fn replaces_child_archive_and_resolves_large_resource_escape() {
    let top = empty("update.rpf");
    let child = empty("sample.rpf");
    let mut inner = ChangeSet::default();
    inner
        .put(
            "test.txt",
            NewEntry::Binary {
                bytes: b"fixture contents".into(),
                storage: Storage::NG_DEFLATE,
            },
        )
        .expect("nested put");
    let child_bytes = rewrite(&child, &inner);
    let mut changes = ChangeSet::default();
    changes
        .put("folder/sample.rpf", NewEntry::Archive(child_bytes))
        .expect("whole child");
    let length = ESCAPE as usize + 36;
    let mut resource = vec![0; length];
    resource[..4].copy_from_slice(b"RSC7");
    changes
        .put(
            "big.ytd",
            NewEntry::Resource {
                bytes: resource,
                system: 1,
                graphics: 2,
            },
        )
        .expect("large resource");
    changes.store_last("big.ytd").expect("store last");
    let bytes = rewrite(&top, &changes);
    let output = Archive::from_bytes(bytes, "update.rpf", top.keys.clone()).expect("read output");
    assert_eq!(
        output
            .read("FOLDER\\SAMPLE.RPF/test.txt")
            .expect("read nested"),
        b"fixture contents"
    );
    let entry = output.find("big.ytd").expect("large resource");
    assert_eq!(entry.entry().stored_len(), length as u64);
    assert!(matches!(
        entry.entry().kind(),
        EntryKind::Resource {
            packed: ESCAPE,
            system: 1,
            graphics: 2
        }
    ));
    assert!(
        rpf::verify(&top, &output, &changes)
            .expect("readback")
            .problems
            .is_empty()
    );
}

fn put_binary(
    changes: &mut ChangeSet,
    path: &str,
    bytes: Vec<u8>,
    storage: Storage,
) -> Result<(), Error> {
    changes.put(path, NewEntry::Binary { bytes, storage })
}

#[test]
fn external_overlay_respects_root_qualified_component_paths() -> Result<(), Error> {
    let seed = empty("update.rpf");
    let mut initial = ChangeSet::default();
    put_binary(&mut initial, "shared.bin", vec![0], Storage::RAW)?;
    let base = Archive::from_bytes(rewrite(&seed, &initial), "update.rpf", seed.keys.clone())?;

    let mut first = ChangeSet::default();
    put_binary(&mut first, "update.rpf/old.bin", vec![1], Storage::RAW)?;
    let previous = Archive::from_bytes(rewrite(&base, &first), "update.rpf", seed.keys.clone())?;
    let provenance = first.entry_provenance(&base, &previous, BTreeSet::new())?;
    assert!(provenance.owned.contains_key("old.bin"));

    let mut outside = ChangeSet::default();
    outside.edit("shared.bin", vec![2])?;
    put_binary(&mut outside, "old.bin", vec![1], Storage::NG_DEFLATE)?;
    put_binary(
        &mut outside,
        "foreign.bin",
        vec![3; 1000],
        Storage::NG_DEFLATE,
    )?;
    let current = Archive::from_bytes(
        rewrite(&previous, &outside),
        "update.rpf",
        seed.keys.clone(),
    )?;

    let mut next = ChangeSet::default();
    next.edit("update.rpf/shared.bin", vec![4])?;
    let report = next.preserve_external(&base, &current, &provenance, false)?;
    assert_eq!(report.conflicts, ["shared.bin"]);
    assert_eq!(report.preserved, BTreeSet::from(["foreign.bin".into()]));
    let output = Archive::from_bytes(rewrite(&base, &next), "update.rpf", seed.keys.clone())?;
    assert!(output.find("old.bin").is_none());
    assert_eq!(output.read("shared.bin")?, [4]);
    assert!(rpf::verify(&base, &output, &next)?.problems.is_empty());
    let from = current.find("foreign.bin").expect("foreign");
    let after = output.find("foreign.bin").expect("preserved");
    assert_eq!(from.entry().kind(), after.entry().kind());
    assert!(from.stored_eq(after)?);
    Ok(())
}
