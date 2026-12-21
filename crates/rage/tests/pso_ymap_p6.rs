//! Unit and real-archive tests for P6 `rage::pso::PsoBuilder` and `rage::rsc::ymap`.
#![allow(clippy::unwrap_used)]

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use rage::{
    crypto::{NgKeys, joaat},
    pso::{Pso, PsoBuilder, decode_ptr, encode_ptr},
    rpf::Archive,
    rsc::{filter_car_generators, read_car_generators},
};

fn build_synthetic_ymap(models: &[u32]) -> Vec<u8> {
    use std::io::Write;
    let mut data = vec![0u8; 0x400];
    // Structures at 0x80 (count = 2), blocks at 0x100 (count = 2).
    write_u32_le(&mut data, 0x20, 0x5000_0080);
    write_u32_le(&mut data, 0x30, 0x5000_0100);
    write_u16_le(&mut data, 0x48, 2);
    write_u16_le(&mut data, 0x4c, 2);

    // Struct 0: CMapData (fields at 0x180, count = 1)
    write_u32_le(&mut data, 0x80, joaat(b"CMapData"));
    write_u32_le(&mut data, 0x80 + 16, 0x5000_0180);
    write_u16_le(&mut data, 0x80 + 30, 1);
    write_u32_le(&mut data, 0x180, joaat(b"carGenerators"));
    write_u32_le(&mut data, 0x180 + 4, 16);

    // Struct 1: CCarGen (width = 32, fields at 0x1a0, count = 1)
    write_u32_le(&mut data, 0xa0, joaat(b"CCarGen"));
    write_u32_le(&mut data, 0xa0 + 16, 0x5000_01a0);
    write_u32_le(&mut data, 0xa0 + 24, 32);
    write_u16_le(&mut data, 0xa0 + 30, 1);
    write_u32_le(&mut data, 0x1a0, joaat(b"carModel"));
    write_u32_le(&mut data, 0x1a0 + 4, 12);

    // Block 0 (id=1): CMapData at 0x200
    write_u32_le(&mut data, 0x100, joaat(b"CMapData"));
    write_u32_le(&mut data, 0x100 + 4, 64);
    write_u32_le(&mut data, 0x100 + 8, 0x5000_0200);

    // Block 1 (id=2): CCarGen at 0x260
    write_u32_le(&mut data, 0x110, joaat(b"CCarGen"));
    write_u32_le(&mut data, 0x110 + 4, (models.len() * 32) as u32);
    write_u32_le(&mut data, 0x110 + 8, 0x5000_0260);

    // CMapData.carGenerators array header at 0x210: ref = (offset=0 << 12) | block_id=2
    write_u32_le(&mut data, 0x210, 2);
    write_u16_le(&mut data, 0x210 + 8, models.len() as u16);
    write_u16_le(&mut data, 0x210 + 10, models.len() as u16);

    for (i, &hash) in models.iter().enumerate() {
        let base = 0x260 + i * 32;
        write_u32_le(&mut data, base, (i as u32) + 1);
        write_u32_le(&mut data, base + 12, hash);
        write_u32_le(&mut data, base + 28, 0xdead_beef);
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"RSC7\x02\x00\x00\x00\x11\x22\x33\x44\x55\x66\x77\x88");
    let mut enc = flate2::write::DeflateEncoder::new(out, flate2::Compression::best());
    enc.write_all(&data).unwrap();
    enc.finish().unwrap()
}

#[test]
fn ymap_compacts_clears_tail_and_zeroes_empty_pointer() {
    let bus = joaat(b"bus");
    let taxi = joaat(b"taxi");
    let blista = joaat(b"blista");
    let raw = build_synthetic_ymap(&[bus, blista, taxi]);
    assert_eq!(
        read_car_generators(&raw).unwrap().model_hashes,
        [bus, blista, taxi]
    );

    // Unrelated filter leaves resource untouched.
    let unrelated: HashSet<u32> = [joaat(b"adder")].into_iter().collect();
    assert!(filter_car_generators(&raw, &unrelated).unwrap().is_none());

    // Partial removal compacts remaining rows and preserves the 16-byte header.
    let excl_partial: HashSet<u32> = [bus, taxi].into_iter().collect();
    let edited = filter_car_generators(&raw, &excl_partial).unwrap().unwrap();
    assert_eq!(edited.removed, 2);
    assert_eq!(&edited.bytes[..16], &raw[..16]);
    assert_eq!(
        read_car_generators(&edited.bytes).unwrap().model_hashes,
        [blista]
    );

    // Full removal zeroes the 8-byte pointer and both u16 counts.
    let excl_all: HashSet<u32> = [bus, taxi, blista].into_iter().collect();
    let empty = filter_car_generators(&raw, &excl_all).unwrap().unwrap();
    assert_eq!(empty.removed, 3);
    assert_eq!(read_car_generators(&empty.bytes).unwrap().count, 0);
}

#[test]
fn pso_builder_pointer_encoding_and_real_ymt_parity_with_node() {
    assert_eq!(decode_ptr(0), None);
    let ptr = encode_ptr(7, 48).unwrap();
    assert_eq!(decode_ptr(ptr), Some((7, 48)));

    let Some((update_path, keys, node_pso)) = locate_real_samples() else {
        return;
    };
    let archive = Archive::open_named(&update_path, "update.rpf", Arc::new(keys)).unwrap();
    verify_pso_rebuild(&archive, "x64/data/carvariations.ymt", &node_pso, false);
    verify_pso_rebuild(&archive, "x64/levels/gta5/popgroups.ymt", &node_pso, true);
}

fn verify_pso_rebuild(archive: &Archive, entry_path: &str, node_pso: &Path, tail_mode: bool) {
    let original = archive.read(entry_path).unwrap();
    let mut builder = PsoBuilder::parse(&original).unwrap();
    let rebuilt = if tail_mode {
        let last_id = builder.blocks().last().unwrap().id;
        let mut data = builder.block(last_id).unwrap().data.clone();
        data.extend_from_slice(&[0u8; 24]);
        builder.replace_block(last_id, data).unwrap();
        builder.rebuild_tail(last_id).unwrap()
    } else {
        let color_id = builder.find_block_id(0x9988_5dd2).unwrap();
        let ptr = builder.append(color_id, &[0u8; 48]).unwrap();
        assert!(decode_ptr(ptr).is_some());
        builder.rebuild().unwrap()
    };

    let parsed = Pso::parse(&rebuilt).unwrap();
    let orig_parsed = Pso::parse(&original).unwrap();
    assert_eq!(parsed.root_block(), orig_parsed.root_block());
    assert_eq!(parsed.blocks().len(), orig_parsed.blocks().len());
    assert_eq!(parsed.structs(), orig_parsed.structs());

    // Cross-check rebuilt PSO using Node's tools/pso.mjs.
    let tmp_file = env::temp_dir().join(if tail_mode {
        "rust-p6-rebuilt-popgroups.ymt"
    } else {
        "rust-p6-rebuilt-carvariations.ymt"
    });
    fs::write(&tmp_file, &rebuilt).unwrap();
    let output = Command::new("node")
        .arg(node_pso)
        .arg(&tmp_file)
        .output()
        .unwrap();
    let _ = fs::remove_file(&tmp_file);
    assert!(
        output.status.success(),
        "tools/pso.mjs failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&format!("blocks {}", parsed.blocks().len())));
    assert!(stdout.contains(&format!("structs {}", parsed.structs().len())));
}

fn locate_real_samples() -> Option<(PathBuf, NgKeys, PathBuf)> {
    let update = env::var_os("RUST_GAME")
        .map(PathBuf::from)
        .map(|g| g.join("update/update.rpf"))
        .filter(|p| p.is_file())
        .or_else(|| {
            let p = PathBuf::from("D:/03_Installers/安装器/backup/update.rpf");
            p.is_file().then_some(p)
        })?;
    let container = PathBuf::from("D:/03_Installers/安装器/GTA5增强版字体包安装器.exe");
    let keys = if container.is_file() {
        NgKeys::from_container(&container).ok()?
    } else {
        NgKeys::from_environment().ok()?
    };
    let node_pso = PathBuf::from("D:/AI-Outputs/Claude/GTA5-英文字体包/tools/pso.mjs");
    if !node_pso.is_file() {
        return None;
    }
    Some((update, keys, node_pso))
}

fn write_u16_le(buf: &mut [u8], at: usize, value: u16) {
    buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32_le(buf: &mut [u8], at: usize, value: u32) {
    buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
