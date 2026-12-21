#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

mod p7_common;

use std::{collections::BTreeMap, fs, path::Path};

use engine::kit::Locale;
use install::{InstallError, InstallRequest, RestoreRequest, install, load_state, restore};
use p7_common::{
    REAL_CONTAINER, Sandbox, add_synthetic_root_kit, compare_rpf_logical, sha256,
    verify_rpf_cache_parity,
};
use serde_json::{Value, json};

#[test]
#[ignore = "requires local vanilla backups and real game exe; run with --release --ignored --nocapture"]
fn p7_full_incremental_unchanged_update2_root_restore_parity() {
    let rust = Sandbox::create("rust-main");
    let kits = ["base", "hud-dark", "tweak-fog", "traffic-custom"];
    let mut p = BTreeMap::from([("traffic_cars".into(), json!(2))]);

    verify_full_and_unchanged(&rust, &kits, &p);
    verify_incremental_append(&rust, &kits, &mut p);
    verify_update2_lifecycle(&rust, &p);
    verify_root_restore(&rust);
    verify_live_process_guard(&rust);
}

fn verify_full_and_unchanged(rust: &Sandbox, kits: &[&str], p: &BTreeMap<String, Value>) {
    let (ro, rt_full) = rust.run_rust_install(kits, p.clone(), None);
    let ro = ro.expect("rust full install failed");
    assert!(!ro.unchanged && !ro.incremental);

    let out1 = rust.root.join("node-out-1");
    let (nc1, nlog1, nt_full) = run_node_out(
        rust,
        &out1,
        "base,hud-dark,tweak-fog,traffic-custom",
        &["traffic_cars=2"],
    );
    assert_eq!(nc1, 0, "node --out full failed:\n{nlog1}");
    assert_eq!(
        compare_rpf_logical(
            &out1.join("mods/update/update.rpf"),
            &rust.game.join("update/update.rpf")
        ),
        Vec::<String>::new()
    );
    verify_rpf_cache_parity(
        &out1.join("rpf.cache"),
        &rust.game.join("rpf.cache"),
        &rust.home.join("backup/rpf.cache"),
        &rust.game.join("update/update.rpf"),
        None,
    );
    println!(
        "[P7 TIMING] Full install (cold): Node(--out)={nt_full:.3}s Rust={rt_full:.3}s {:?}",
        ro.timings
    );

    println!("[P7 TIMING] Full transaction {:?}", ro.transaction_timings);
    let (ro2, rt_unch) = rust.run_rust_install(kits, p.clone(), None);
    assert!(ro2.expect("rust unchanged failed").unchanged);
    println!("[P7 TIMING] Unchanged: Rust={rt_unch:.4}s");
}

fn verify_incremental_append(rust: &Sandbox, kits: &[&str], p: &mut BTreeMap<String, Value>) {
    p.insert("traffic_cars".into(), json!(1.5));
    let (ro3, rt_inc1) = rust.run_rust_install(kits, p.clone(), None);
    let ro3 = ro3.expect("rust incremental 1 failed");
    assert!(
        ro3.incremental,
        "rust should run incremental append, fallback={:?}",
        ro3.incremental_fallback
    );
    let out2 = rust.root.join("node-out-2");
    let (nc2, nlog2, nt_inc) = run_node_out(
        rust,
        &out2,
        "base,hud-dark,tweak-fog,traffic-custom",
        &["traffic_cars=1.5"],
    );
    assert_eq!(nc2, 0, "node --out inc failed:\n{nlog2}");
    assert_eq!(
        compare_rpf_logical(
            &out2.join("mods/update/update.rpf"),
            &rust.game.join("update/update.rpf")
        ),
        Vec::<String>::new()
    );
    verify_rpf_cache_parity(
        &out2.join("rpf.cache"),
        &rust.game.join("rpf.cache"),
        &rust.home.join("backup/rpf.cache"),
        &rust.game.join("update/update.rpf"),
        None,
    );

    p.insert("traffic_cars".into(), json!(1.8));
    let (ro3b, rt_inc2) = rust.run_rust_install(kits, p.clone(), None);
    let ro3b = ro3b.expect("rust warm incremental failed");
    assert!(ro3b.incremental);
    println!(
        "[P7 TIMING] Incremental append: Rust(1st)={rt_inc1:.3}s Rust(warm)={rt_inc2:.3}s (cache={:?}, {:?}) Node(--out)={nt_inc:.3}s",
        ro3b.cache_stats, ro3b.timings
    );
}

fn verify_update2_lifecycle(rust: &Sandbox, params: &BTreeMap<String, Value>) {
    let kits_u2 = [
        "base",
        "hud-dark",
        "tweak-fog",
        "traffic-custom",
        "bilingual-subtitles",
    ];
    let (r1, t1) = rust.run_rust_install(&kits_u2, params.clone(), None);
    let r1 = r1.expect("rust update2 gen failed");
    assert!(r1.update2_generated && !r1.update2_reused);
    let out_u2 = rust.root.join("node-out-u2");
    let (nc, nlog, _) = run_node_out(
        rust,
        &out_u2,
        "base,hud-dark,tweak-fog,traffic-custom,bilingual-subtitles",
        &["traffic_cars=1.8"],
    );
    assert_eq!(nc, 0, "node --out u2 failed:\n{nlog}");
    assert_eq!(
        compare_rpf_logical(
            &out_u2.join("mods/update/update2.rpf"),
            &rust.game.join("update/update2.rpf")
        ),
        Vec::<String>::new()
    );

    let (r2, t2) = rust.run_rust_install(
        &["base", "hud-dark", "traffic-custom", "bilingual-subtitles"],
        params.clone(),
        None,
    );
    let r2 = r2.expect("rust update2 reuse failed");
    assert!(r2.update2_reused && !r2.update2_generated && r2.incremental);
    assert_eq!(
        compare_rpf_logical(
            &out_u2.join("mods/update/update2.rpf"),
            &rust.game.join("update/update2.rpf")
        ),
        Vec::<String>::new()
    );

    let (r3, t3) = rust.run_rust_install(
        &["base", "hud-dark", "traffic-custom"],
        params.clone(),
        None,
    );
    let r3 = r3.expect("rust update2 vanilla restore failed");
    assert!(!r3.update2_reused && !r3.update2_generated);
    let vanilla_upd2_sha = sha256(&rust.home.join("backup/update2.rpf"));
    assert_eq!(
        sha256(&rust.game.join("update/update2.rpf")),
        vanilla_upd2_sha
    );
    assert!(load_state(&rust.home.join("backup")).game["update2.rpf"].vanilla);
    println!(
        "[P7 PARITY] update2.rpf gen({t1:.3}s) -> reuse({t2:.3}s) -> vanilla restore({t3:.3}s): 0 diffs"
    );
}

fn verify_root_restore(rust: &Sandbox) {
    add_synthetic_root_kit(&rust.home.join("kits"));
    fs::write(rust.game.join("existing_root.ini"), b"vanilla-ini").unwrap();

    rust.run_rust_install(
        &["base", "hud-dark", "test-root-kit"],
        BTreeMap::new(),
        None,
    )
    .0
    .unwrap();
    assert_eq!(
        fs::read(rust.game.join("existing_root.ini")).unwrap(),
        b"kit-replaced-existing"
    );
    assert_eq!(
        fs::read(rust.home.join("backup/root/existing_root.ini")).unwrap(),
        b"vanilla-ini"
    );

    fs::write(rust.game.join("sub/keep.cfg"), b"user-kept-edit").unwrap();
    rust.run_rust_install(
        &["base", "tweak-fog", "test-root-kit"],
        BTreeMap::new(),
        None,
    )
    .0
    .unwrap();
    assert_eq!(
        fs::read(rust.game.join("sub/keep.cfg")).unwrap(),
        b"user-kept-edit"
    );

    let (res, t_restore) = rust.run_rust_restore();
    assert_eq!(res.unwrap().restored_root_files, 3);
    for (rel, bname) in [
        ("update/update.rpf", "update.rpf"),
        ("update/update2.rpf", "update2.rpf"),
        ("rpf.cache", "rpf.cache"),
    ] {
        let want = sha256(&rust.home.join("backup").join(bname));
        assert_eq!(sha256(&rust.game.join(rel)), want, "restore mismatch {rel}");
    }
    assert_eq!(
        fs::read(rust.game.join("existing_root.ini")).unwrap(),
        b"vanilla-ini"
    );
    assert!(!rust.game.join("sub").exists());
    let st = load_state(&rust.home.join("backup"));
    assert!(st.installed.is_empty() && st.install_cache.is_none());
    assert_eq!(st.params.get("traffic_cars"), Some(&json!(1.8)));
    println!("[P7 TIMING] Restore={t_restore:.3}s");
}

fn verify_live_process_guard(rust: &Sandbox) {
    if !install::ProcessChecker::default().is_game_running_fresh() {
        return;
    }
    let req = InstallRequest {
        home_dir: rust.home.clone(),
        game_dir: rust.game.clone(),
        kit_ids: vec!["base".into()],
        extra_kits: Vec::new(),
        params: BTreeMap::new(),
        locale: Locale::ZhCn,
        vanilla_dir: None,
        key_container: Some(REAL_CONTAINER.into()),
        product_version: None,
        skip_process_check: false,
        verify_game_files: true,
        crash_point: None,
    };
    assert!(matches!(
        install(&req, None),
        Err(InstallError::GameRunning(_))
    ));
    let rreq = RestoreRequest {
        home_dir: rust.home.clone(),
        game_dir: rust.game.clone(),
        skip_process_check: false,
        verify_game_files: true,
    };
    assert!(matches!(
        restore(&rreq, None),
        Err(InstallError::GameRunning(_))
    ));
    println!("[P7 GUARD] Live GTA5_Enhanced.exe process check blocked install & restore: OK");
}

fn run_node_out(sb: &Sandbox, out_dir: &Path, kits: &str, sets: &[&str]) -> (i32, String, f64) {
    let mut args = vec![
        "--game".to_owned(),
        sb.game.to_string_lossy().into_owned(),
        "--kits".to_owned(),
        kits.to_owned(),
        "--out".to_owned(),
        out_dir.to_string_lossy().into_owned(),
    ];
    for s in sets {
        args.push("--set".to_owned());
        args.push((*s).to_owned());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    sb.run_node(&refs, &[])
}
