#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

mod p7_common;

use std::{collections::BTreeMap, fs, time::Instant};

use engine::kit::Locale;
use install::{
    PatchImportRequest, apply_gtakit_patch, import_gtakit, journal_path, recover_incremental,
};
use p7_common::{REAL_CONTAINER, Sandbox, build_test_gtakit, sha256};
use rage::rpf::CrashPoint;
use serde_json::{Value, json};

#[test]
#[ignore = "requires local vanilla backups and real game exe; run with --release --ignored --nocapture"]
fn p7_crash_recovery_real_archive_and_node_journal_compat() {
    let sb = Sandbox::create("crash-rust");
    let kits = ["base", "hud-dark", "traffic-custom"];
    let p1 = BTreeMap::from([("traffic_cars".into(), json!(2))]);
    let p2 = BTreeMap::from([("traffic_cars".into(), json!(1.5))]);
    let p3 = BTreeMap::from([("traffic_cars".into(), json!(1.8))]);

    sb.run_rust_install(&kits, p1, None).0.unwrap();
    let pre_sha1 = sha256(&sb.game.join("update/update.rpf"));
    let pre_size1 = fs::metadata(sb.game.join("update/update.rpf"))
        .unwrap()
        .len();
    assert!(
        sb.run_rust_install(&kits, p2.clone(), Some(CrashPoint::AfterAppend))
            .0
            .is_err()
    );
    assert!(journal_path(&sb.home.join("backup")).is_file());
    assert!(
        fs::metadata(sb.game.join("update/update.rpf"))
            .unwrap()
            .len()
            > pre_size1
    );
    let t0 = Instant::now();
    assert!(recover_incremental(&sb.home.join("backup")).unwrap());
    let rec1 = t0.elapsed().as_secs_f64();
    assert_eq!(sha256(&sb.game.join("update/update.rpf")), pre_sha1);
    println!("[P7 CRASH] Rust after-append -> Rust recover ({rec1:.3}s): byte-identical");

    sb.run_rust_install(&kits, p2, None).0.unwrap();
    let pre_sha2 = sha256(&sb.game.join("update/update.rpf"));
    assert!(
        sb.run_rust_install(&kits, p3, Some(CrashPoint::MidHeader))
            .0
            .is_err()
    );
    let jpath = journal_path(&sb.home.join("backup"));
    assert!(jpath.is_file());
    assert_ne!(sha256(&sb.game.join("update/update.rpf")), pre_sha2);

    let jval: Value = serde_json::from_str(&fs::read_to_string(&jpath).unwrap()).unwrap();
    for key in ["target", "size", "atimeMs", "mtimeMs", "head"] {
        assert!(jval.get(key).is_some(), "journal missing Node key {key}");
    }
    let t1 = Instant::now();
    assert!(recover_incremental(&sb.home.join("backup")).unwrap());
    let rec2 = t1.elapsed().as_secs_f64();
    assert_eq!(sha256(&sb.game.join("update/update.rpf")), pre_sha2);
    assert!(!jpath.exists());
    println!("[P7 CRASH] Rust mid-header -> Rust recover ({rec2:.3}s): byte-identical");
}

#[test]
#[ignore = "requires local vanilla backups and real game exe; run with --release --ignored --nocapture"]
fn p7_gtakit_import_parity_and_patch() {
    let sb = Sandbox::create("gtakit");
    let pkg = sb.root.join("test-import.gtakit");
    build_test_gtakit(&pkg, "test-import-kit", false);

    let node_kits = sb.root.join("node-import-home/kits");
    let rust_kits = sb.root.join("rust-import-home/kits");
    fs::create_dir_all(&node_kits).unwrap();
    fs::create_dir_all(&rust_kits).unwrap();
    let out = std::process::Command::new("node")
        .arg(p7_common::NODE_CLI)
        .arg(sb.root.join("node-import-home"))
        .arg(REAL_CONTAINER)
        .args(["--import", pkg.to_str().unwrap()])
        .env("FONTPACK_DEV_OUT", sb.root.join("installer-dev.cjs"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "node import failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let r_out = import_gtakit(&pkg, &rust_kits, Locale::ZhCn, None).unwrap();
    assert_eq!(
        fs::read(node_kits.join("test-import-kit/data/marker.txt")).unwrap(),
        fs::read(r_out.destination.join("data/marker.txt")).unwrap()
    );
    assert_eq!(
        fs::read(node_kits.join("test-import-kit/kit.json")).unwrap(),
        fs::read(r_out.destination.join("kit.json")).unwrap()
    );

    verify_patch_gtakit(&sb);
    println!("[P7 PARITY] .gtakit import parity & patch=true: OK");
}

fn verify_patch_gtakit(sb: &Sandbox) {
    sb.run_rust_install(&["base", "hud-dark"], BTreeMap::new(), None)
        .0
        .unwrap();
    let patch_pkg = sb.root.join("test-patch.gtakit");
    build_test_gtakit(&patch_pkg, "test-patch-kit", true);
    let patch_res = apply_gtakit_patch(
        &PatchImportRequest {
            home_dir: sb.home.clone(),
            game_dir: sb.game.clone(),
            gtakit_path: patch_pkg,
            locale: Locale::ZhCn,
            vanilla_dir: None,
            key_container: Some(REAL_CONTAINER.into()),
            skip_process_check: true,
        },
        None,
        None,
    )
    .expect("apply_gtakit_patch failed");
    assert_eq!(patch_res.kit_id, "test-patch-kit");
    assert_eq!(
        fs::read(sb.game.join("patch_marker.txt")).unwrap(),
        b"gtakit-imported-payload-v1"
    );
    assert!(!fs::read_dir(&sb.home).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".patch-")
    }));
}

#[test]
#[ignore = "profiling breakdown; run with --release --ignored --nocapture"]
fn p7_perf_breakdown() {
    let sb = Sandbox::create("perf");
    for (label, kits) in [
        (
            "without-base",
            &["hud-dark", "tweak-fog", "traffic-custom"][..],
        ),
        (
            "with-base",
            &["base", "hud-dark", "tweak-fog", "traffic-custom"][..],
        ),
    ] {
        let mut p = BTreeMap::from([("traffic_cars".into(), json!(2))]);
        let (r1, t1) = sb.run_rust_install(kits, p.clone(), None);
        let r1 = r1.unwrap();
        let (r2, t2) = sb.run_rust_install(kits, p.clone(), None);
        let r2 = r2.unwrap();
        assert!(r2.unchanged);
        p.insert("traffic_cars".into(), json!(1.5));
        let (r3, t3) = sb.run_rust_install(kits, p.clone(), None);
        let r3 = r3.unwrap();
        p.insert("traffic_cars".into(), json!(1.8));
        let (r4, t4) = sb.run_rust_install(kits, p, None);
        let r4 = r4.unwrap();
        println!(
            "[PERF {label}] 1st={t1:.3}s inc={} {:?} cache={:?}",
            r1.incremental, r1.timings, r1.cache_stats
        );
        println!("[PERF {label}] unch={t2:.4}s {:?}", r2.transaction_timings);
        for (phase, result) in [("full", &r1), ("inc1", &r3), ("inc2", &r4)] {
            println!(
                "[PERF {label}] transaction {phase} {:?}",
                result.transaction_timings
            );
        }
        println!(
            "[PERF {label}] inc1={t3:.3}s inc={} {:?} cache={:?}",
            r3.incremental, r3.timings, r3.cache_stats
        );
        println!(
            "[PERF {label}] inc2={t4:.3}s inc={} {:?} cache={:?}",
            r4.incremental, r4.timings, r4.cache_stats
        );
        sb.run_rust_restore().0.unwrap();
    }
}

#[test]
#[ignore = "requires real vanilla archives; run with --release --ignored --nocapture"]
fn p7_append_falls_back_for_missing_layout_or_changed_stamp() {
    let sb = Sandbox::create("append-fallback");
    let kits = ["hud-dark", "traffic-custom"];
    let params = |cars| BTreeMap::from([("traffic_cars".into(), json!(cars))]);
    let backup = sb.home.join("backup");
    let target = sb.game.join("update/update.rpf");
    let layout = install::layout_path(&backup);

    sb.run_rust_install(&kits, params(2.0), None).0.unwrap();
    fs::remove_file(&layout).unwrap();
    let missing = sb.run_rust_install(&kits, params(1.5), None).0.unwrap();
    assert!(!missing.incremental);
    assert_eq!(
        missing.incremental_fallback.as_deref(),
        Some("no layout from the previous install")
    );

    let f = fs::OpenOptions::new().write(true).open(target).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();
    drop(f);
    let changed = sb.run_rust_install(&kits, params(1.8), None).0.unwrap();
    assert!(!changed.incremental);
    assert_eq!(
        changed.incremental_fallback.as_deref(),
        Some("game update.rpf changed since the last install")
    );
}
