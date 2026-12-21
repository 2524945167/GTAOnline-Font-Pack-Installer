#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use support::{
    FixtureSlot, LocalServer, MockLauncher, TempDir, TestKeypair, build_signed_release,
    make_test_config, serve_standard_fixture, write_response,
};
use update::{UpdateError, UpdatePhase, Updater, sha256_bytes};

fn setup_normal_home(home: &std::path::Path, exe_path: &std::path::Path) {
    fs::create_dir_all(home.join("kits").join("obsolete")).unwrap();
    fs::write(exe_path, b"old-exe").unwrap();
    fs::write(home.join("unchanged.txt"), b"same-content").unwrap();
    fs::write(home.join("kits/obsolete/old.txt"), b"bye").unwrap();
}

#[test]
fn normal_update_hash_cache_remove_exe_restart_and_startup_cleanup() {
    let tmp = TempDir::new("normal");
    let home = tmp.path().join("home");
    let exe_path = home.join("installed.exe");
    setup_normal_home(&home, &exe_path);

    let keys = TestKeypair::from_seed([1u8; 32]);
    let slot = FixtureSlot::default();
    let hits = Arc::new(AtomicUsize::new(0));
    let server = serve_standard_fixture(slot.clone(), hits.clone());

    *slot.lock().unwrap() = build_signed_release(
        &server.base_url,
        "1.1.0",
        vec![
            ("rust.exe", b"new-exe-bytes", Some("exe")),
            ("unchanged.txt", b"same-content", None),
            ("kits/new/data.txt", b"fresh-file", None),
        ],
        vec!["kits/obsolete/old.txt"],
        &keys,
    );

    let launcher = Arc::new(MockLauncher::default());
    let cfg = make_test_config(
        &home,
        Some(exe_path.clone()),
        server.base_url.clone(),
        keys.public_b64.clone(),
        launcher.clone(),
    );
    let updater = Updater::new(cfg).unwrap();

    let checked = updater.check();
    assert_eq!(checked.state, UpdatePhase::Available);
    assert_eq!(checked.files, Some(2));
    assert_eq!(checked.exe, Some(true));
    assert!(home.join(".update/hashes.json").is_file());

    assert_eq!(updater.download().state, UpdatePhase::Ready);
    assert_eq!(hits.load(Ordering::Relaxed), 2);
    assert!(matches!(updater.apply(|| true), Err(UpdateError::Busy)));

    let applied = updater.apply(|| false).unwrap();
    assert_eq!(applied.state, UpdatePhase::Restarting);
    assert_eq!(applied.restart, Some(true));
    assert_eq!(applied.version.as_deref(), Some("1.1.0"));
    assert_applied_and_cleaned(
        &home,
        &exe_path,
        &server.base_url,
        keys.public_b64,
        launcher,
    );
}

#[test]
fn puts_the_old_version_back_when_the_new_one_does_not_start() {
    let tmp = TempDir::new("blocked");
    let home = tmp.path().join("home");
    let exe_path = home.join("installed.exe");
    setup_normal_home(&home, &exe_path);
    let keys = TestKeypair::from_seed([2u8; 32]);
    let slot = FixtureSlot::default();
    let server = serve_standard_fixture(slot.clone(), Arc::new(AtomicUsize::new(0)));
    *slot.lock().unwrap() = build_signed_release(
        &server.base_url,
        "1.1.0",
        vec![
            ("rust.exe", b"new-exe-bytes", Some("exe")),
            ("unchanged.txt", b"same-content", None),
            ("kits/new/data.txt", b"fresh-file", None),
        ],
        vec!["kits/obsolete/old.txt"],
        &keys,
    );
    let launcher = Arc::new(MockLauncher {
        blocked: true,
        ..MockLauncher::default()
    });
    let updater = Updater::new(make_test_config(
        &home,
        Some(exe_path.clone()),
        server.base_url.clone(),
        keys.public_b64.clone(),
        launcher,
    ))
    .unwrap();
    updater.check();
    updater.download();

    let status = updater.apply(|| false).unwrap();
    assert_eq!(status.state, UpdatePhase::Ready);
    assert!(status.error.is_some());
    assert_eq!(fs::read(&exe_path).unwrap(), b"old-exe");
    assert!(home.join("kits/obsolete/old.txt").is_file());
    assert!(!home.join("kits/new/data.txt").exists());
    assert!(!home.join("installed.exe.recode-old").exists());
    assert!(!home.join(".update/cleanup.json").exists());
}

fn assert_applied_and_cleaned(
    home: &std::path::Path,
    exe_path: &std::path::Path,
    base_url: &str,
    public_key: String,
    launcher: Arc<MockLauncher>,
) {
    assert_eq!(fs::read(exe_path).unwrap(), b"new-exe-bytes");
    assert!(!home.join("rust.exe").exists());
    assert_eq!(
        fs::read(home.join("kits/new/data.txt")).unwrap(),
        b"fresh-file"
    );
    assert!(!home.join("kits/obsolete/old.txt").exists());
    assert_eq!(
        launcher.launched.lock().unwrap().as_slice(),
        std::slice::from_ref(&exe_path.to_path_buf())
    );

    let cfg2 = make_test_config(
        home,
        Some(exe_path.to_path_buf()),
        base_url.to_string(),
        public_key,
        launcher,
    );
    let _updater2 = Updater::new(cfg2).unwrap();
    assert!(!home.join("installed.exe.recode-old").exists());
    assert!(!home.join("kits/obsolete").exists());
    assert!(!home.join(".update/cleanup.json").exists());
}

#[test]
fn tampered_manifest_fails_signature_check() {
    let tmp = TempDir::new("tampered");
    let keys = TestKeypair::from_seed([2u8; 32]);
    let manifest = br#"{"app":"RECODE","version":"1.2.0","files":[]}"#;
    let sig = keys.sign_b64(manifest);
    let tampered = br#"{"app":"RECODE","version":"9.9.9","files":[]}"#.to_vec();

    let server = LocalServer::start(Arc::new(move |path, _, stream| {
        if path == "/update.json" {
            write_response(stream, "200 OK", &[], &tampered);
        } else if path == "/update.sig" {
            write_response(stream, "200 OK", &[], sig.as_bytes());
        } else {
            write_response(stream, "404 Not Found", &[], b"");
        }
    }));

    let cfg = make_test_config(
        tmp.path(),
        None,
        server.base_url.clone(),
        keys.public_b64,
        Arc::new(MockLauncher::default()),
    );
    let st = Updater::new(cfg).unwrap().check();
    assert_eq!(st.state, UpdatePhase::Error);
    assert_eq!(st.where_failed.as_deref(), Some("check"));
    assert!(
        st.error
            .as_deref()
            .is_some_and(|e| e.contains("签名校验失败"))
    );
}

#[test]
fn sha_mismatch_reports_download_error_and_clears_part() {
    let tmp = TempDir::new("bad-sha");
    let keys = TestKeypair::from_seed([3u8; 32]);
    let expected = b"expected-payload".to_vec();
    let sha = sha256_bytes(&expected);

    let slot = FixtureSlot::default();
    let slot_srv = slot.clone();
    let server = LocalServer::start(Arc::new(move |path, _, stream| {
        let guard = slot_srv.lock().unwrap();
        if path == "/update.json" {
            write_response(stream, "200 OK", &[], &guard.manifest);
        } else if path == "/update.sig" {
            write_response(stream, "200 OK", &[], guard.sig.as_bytes());
        } else {
            write_response(stream, "200 OK", &[], b"corrupted-payloa");
        }
    }));

    *slot.lock().unwrap() = build_signed_release(
        &server.base_url,
        "1.1.0",
        vec![("a.bin", &expected, None)],
        vec![],
        &keys,
    );

    let cfg = make_test_config(
        tmp.path(),
        None,
        server.base_url.clone(),
        keys.public_b64,
        Arc::new(MockLauncher::default()),
    );
    let updater = Updater::new(cfg).unwrap();
    assert_eq!(updater.check().state, UpdatePhase::Available);
    let st = updater.download();
    assert_eq!(st.state, UpdatePhase::Error);
    assert_eq!(st.where_failed.as_deref(), Some("download"));
    assert!(
        st.error
            .as_deref()
            .is_some_and(|e| e.contains("校验不一致"))
    );
    assert!(
        !tmp.path()
            .join(".update")
            .join(format!("{sha}.part"))
            .exists()
    );
}

#[test]
fn deduplicates_identical_sha_across_paths_and_rolls_back_on_apply_failure() {
    let tmp = TempDir::new("dedup-rollback");
    let home = tmp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("first.txt"), b"original-first").unwrap();

    let keys = TestKeypair::from_seed([6u8; 32]);
    let shared = b"shared-blob-data".to_vec();
    let other = b"other-blob".to_vec();
    let other_sha = sha256_bytes(&other);

    let slot: FixtureSlot = Arc::new(Mutex::default());
    let hits = Arc::new(AtomicUsize::new(0));
    let server = serve_standard_fixture(slot.clone(), hits.clone());

    *slot.lock().unwrap() = build_signed_release(
        &server.base_url,
        "1.1.0",
        vec![
            ("first.txt", &shared, None),
            ("copy1.txt", &shared, None),
            ("copy2.txt", &shared, None),
            ("last.txt", &other, None),
        ],
        vec![],
        &keys,
    );

    let cfg = make_test_config(
        &home,
        None,
        server.base_url.clone(),
        keys.public_b64,
        Arc::new(MockLauncher::default()),
    );
    let updater = Updater::new(cfg).unwrap();
    assert_eq!(updater.check().files, Some(4));
    let dl = updater.download();
    assert_eq!(dl.state, UpdatePhase::Ready);
    assert_eq!(hits.load(Ordering::Relaxed), 2);
    assert_eq!(
        dl.progress.as_ref().unwrap().done,
        (shared.len() * 3 + other.len()) as u64
    );

    // Inject apply failure by deleting the last staged blob before apply.
    fs::remove_file(home.join(".update").join(&other_sha)).unwrap();
    let failed = updater.apply(|| false).unwrap();
    assert_eq!(failed.state, UpdatePhase::Ready);
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|e| e.contains("已还原"))
    );
    assert_eq!(fs::read(home.join("first.txt")).unwrap(), b"original-first");
    assert!(!home.join("copy1.txt").exists());
    assert!(!home.join("copy2.txt").exists());
}
