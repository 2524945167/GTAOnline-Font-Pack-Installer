#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::{cmp::Ordering, path::Path};

use support::TestKeypair;
use update::{
    DEFAULT_PUBLIC_KEY_B64, ManifestFile, UpdateError, UpdatePhase, UpdateStatus, compare_versions,
    decode_spki_public_key, is_safe_rel_path, is_valid_sha256, is_valid_version,
    parse_and_validate_manifest, resolve_home_path, resolve_target_path, sha256_bytes,
    verify_manifest_signature,
};

#[test]
fn version_comparison_and_validation() {
    assert!(is_valid_version("1.2"));
    assert!(is_valid_version("1.2.2"));
    assert!(is_valid_version("1.9.1.4"));
    assert!(!is_valid_version("1"));
    assert!(!is_valid_version("1.2.3.4.5"));
    assert!(!is_valid_version("v1.2.2"));

    assert_eq!(compare_versions("1.2.2", "1.2.2"), Ordering::Equal);
    assert_eq!(compare_versions("1.2", "1.2.0"), Ordering::Equal);
    assert_eq!(compare_versions("1.2.10", "1.2.2"), Ordering::Greater);
    assert_eq!(compare_versions("1.1.9", "1.2.0"), Ordering::Less);
}

#[test]
fn path_safety_and_target_resolution() {
    assert!(is_safe_rel_path("features.json"));
    assert!(is_safe_rel_path("kits/base/kit.json"));
    assert!(!is_safe_rel_path(""));
    assert!(!is_safe_rel_path("../escape"));
    assert!(!is_safe_rel_path("a/../b"));
    assert!(!is_safe_rel_path("./a"));
    assert!(!is_safe_rel_path("/abs/path"));
    assert!(!is_safe_rel_path(r"a\b"));
    assert!(!is_safe_rel_path("C:/evil"));
    assert!(!is_safe_rel_path(&"a".repeat(400)));

    let home = Path::new(r"D:\installer");
    let exe = Path::new(r"D:\installer\rust.exe");
    assert_eq!(
        resolve_home_path(home, "kits/base/kit.json").unwrap(),
        home.join("kits").join("base").join("kit.json")
    );
    assert!(resolve_home_path(home, "../evil").is_err());

    let exe_entry = ManifestFile {
        path: "any.exe".to_string(),
        sha256: sha256_bytes(b"bin"),
        size: 3,
        url: "https://example.com/bin".to_string(),
        role: Some("exe".to_string()),
    };
    assert_eq!(
        resolve_target_path(home, Some(exe), &exe_entry).unwrap(),
        Some(exe.to_path_buf())
    );
    assert_eq!(resolve_target_path(home, None, &exe_entry).unwrap(), None);
}

#[test]
fn manifest_validation_and_ed25519_verification() {
    // Built-in SPKI public key must decode cleanly.
    assert!(decode_spki_public_key(DEFAULT_PUBLIC_KEY_B64).is_ok());

    let keys = TestKeypair::from_seed([7u8; 32]);
    let sha = sha256_bytes(b"hello");
    assert!(is_valid_sha256(&sha));

    let valid_json = format!(
        r#"{{"app":"RECODE","version":"1.3.0","files":[{{"path":"a.txt","sha256":"{sha}","size":5,"url":"https://example.com/{sha}"}}],"remove":["old/file.txt"]}}"#
    );
    let sig = keys.sign_b64(valid_json.as_bytes());
    verify_manifest_signature(valid_json.as_bytes(), &sig, &keys.public_b64).unwrap();

    // Tampered manifest bytes must fail verification.
    let tampered = valid_json.replace("1.3.0", "1.3.1");
    assert!(matches!(
        verify_manifest_signature(tampered.as_bytes(), &sig, &keys.public_b64),
        Err(UpdateError::InvalidSignature)
    ));

    // Wrong key must fail verification.
    let other_keys = TestKeypair::from_seed([9u8; 32]);
    assert!(matches!(
        verify_manifest_signature(valid_json.as_bytes(), &sig, &other_keys.public_b64),
        Err(UpdateError::InvalidSignature)
    ));

    let parsed = parse_and_validate_manifest(valid_json.as_bytes(), false).unwrap();
    assert_eq!(parsed.version, "1.3.0");

    // HTTP URLs are rejected unless `allow_http` is set (RUST_UPDATE_BASE).
    let http_json = valid_json.replace("https://", "http://");
    assert!(parse_and_validate_manifest(http_json.as_bytes(), false).is_err());
    assert!(parse_and_validate_manifest(http_json.as_bytes(), true).is_ok());

    // Traversal in `remove` is rejected.
    let bad_rm = valid_json.replace("old/file.txt", "../escape.txt");
    assert!(matches!(
        parse_and_validate_manifest(bad_rm.as_bytes(), false),
        Err(UpdateError::InvalidManifestPath(_))
    ));
}

#[test]
fn update_status_json_shape_matches_frontend_contract() {
    let mut st = UpdateStatus::idle("1.2.2".to_string(), "2524945167/RECODE".to_string());
    st.state = UpdatePhase::Error;
    st.error = Some("网络失败".to_string());
    st.where_failed = Some("check".to_string());

    let val = serde_json::to_value(&st).unwrap();
    assert_eq!(val["state"], "error");
    assert_eq!(val["current"], "1.2.2");
    assert_eq!(val["where"], "check");
    assert!(val.get("where_failed").is_none());
    assert!(val.get("progress").is_none());
}

#[test]
#[ignore = "hits live GitHub release (read-only manifest and signature check)"]
fn live_github_readonly_manifest_check() {
    let tmp = support::TempDir::new("live-github");
    let mut cfg = update::UpdateConfig::new(tmp.path(), None);
    cfg.base_url = None;
    let updater = update::Updater::new(cfg).unwrap();
    let st = updater.check();
    assert!(
        matches!(st.state, UpdatePhase::None | UpdatePhase::Available),
        "live check failed: {st:?}"
    );
    assert!(st.latest.is_some());
    assert!(st.tag.is_some());
    eprintln!(
        "LIVE_GITHUB_OK state={:?} latest={:?} tag={:?} files={:?} bytes={:?}",
        st.state, st.latest, st.tag, st.files, st.bytes
    );
}

#[test]
fn license_tokens_only_pass_with_the_key_that_signed_them() {
    use ed25519_dalek::{Signer, SigningKey};
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let public = update::encode_spki_public_key(key.verifying_key().as_bytes());
    let license = update::License {
        id: "0A1B2C3D".into(),
        date: "2026-12-19".into(),
    };
    let token = license.issue(|bytes| key.sign(bytes).to_bytes()).unwrap();
    assert_eq!(
        update::License::read(&format!(" {token}\r\n"), &public).unwrap(),
        license
    );
    assert!(update::License::read(&token, update::DEFAULT_PUBLIC_KEY_B64).is_err());
    let (payload, signature) = token.split_once('.').unwrap();
    assert!(update::License::read(&format!("{payload}A.{signature}"), &public).is_err());
    assert!(update::License::read("", &public).is_err());
}
