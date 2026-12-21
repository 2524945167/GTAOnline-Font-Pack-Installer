#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::{
    fs,
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use support::{
    FixtureSlot, LocalServer, MockLauncher, TempDir, TestKeypair, build_signed_release,
    make_test_config, write_response,
};
use update::{UpdatePhase, Updater, sha256_bytes};

fn start_resume_server(
    slot: FixtureSlot,
    payload_a: Vec<u8>,
    payload_b: Vec<u8>,
    bad_range_sent: Arc<AtomicBool>,
    resumed_b_offset: Arc<AtomicUsize>,
) -> LocalServer {
    let sha_a = sha256_bytes(&payload_a);
    let sha_b = sha256_bytes(&payload_b);
    LocalServer::start(Arc::new(move |path, range, stream| {
        if path == "/update.json" {
            write_response(stream, "200 OK", &[], &slot.lock().unwrap().manifest);
        } else if path == "/update.sig" {
            write_response(stream, "200 OK", &[], slot.lock().unwrap().sig.as_bytes());
        } else if path == format!("/blobs/{sha_a}") {
            if range.is_some() && !bad_range_sent.swap(true, Ordering::AcqRel) {
                let hdr = [("Content-Range", format!("bytes 0-10/{}", payload_a.len()))];
                write_response(stream, "206 Partial Content", &hdr, &payload_a[..11]);
            } else {
                write_response(stream, "200 OK", &[], &payload_a);
            }
        } else if path == format!("/blobs/{sha_b}") {
            let off = range.unwrap_or(0) as usize;
            resumed_b_offset.store(off, Ordering::Relaxed);
            if off > 0 {
                let hdr = [(
                    "Content-Range",
                    format!("bytes {off}-{}/{}", payload_b.len() - 1, payload_b.len()),
                )];
                write_response(stream, "206 Partial Content", &hdr, &payload_b[off..]);
            } else {
                write_response(stream, "200 OK", &[], &payload_b);
            }
        }
    }))
}

#[test]
fn resume_with_bad_range_recovery_and_valid_206_resume() {
    let tmp = TempDir::new("resume");
    let keys = TestKeypair::from_seed([4u8; 32]);
    let payload_a: Vec<u8> = (0u8..200).collect();
    let payload_b: Vec<u8> = (50u8..250).collect();
    let sha_a = sha256_bytes(&payload_a);
    let sha_b = sha256_bytes(&payload_b);

    let stage = tmp.path().join(".update");
    fs::create_dir_all(&stage).unwrap();
    fs::write(stage.join(format!("{sha_a}.part")), &payload_a[..80]).unwrap();
    fs::write(stage.join(format!("{sha_b}.part")), &payload_b[..90]).unwrap();

    let slot = FixtureSlot::default();
    let bad_range_sent = Arc::new(AtomicBool::new(false));
    let resumed_b_offset = Arc::new(AtomicUsize::new(0));
    let server = start_resume_server(
        slot.clone(),
        payload_a.clone(),
        payload_b.clone(),
        bad_range_sent.clone(),
        resumed_b_offset.clone(),
    );

    *slot.lock().unwrap() = build_signed_release(
        &server.base_url,
        "1.1.0",
        vec![("a.bin", &payload_a, None), ("b.bin", &payload_b, None)],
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
    assert_eq!(updater.download().state, UpdatePhase::Ready);
    assert!(bad_range_sent.load(Ordering::Acquire));
    assert_eq!(resumed_b_offset.load(Ordering::Relaxed), 90);
    assert_eq!(fs::read(stage.join(&sha_a)).unwrap(), payload_a);
    assert_eq!(fs::read(stage.join(&sha_b)).unwrap(), payload_b);
}

fn start_slow_cancel_server(
    slot: FixtureSlot,
    payload: Vec<u8>,
    first_chunk_sent: Arc<AtomicBool>,
    seen_resume: Arc<AtomicUsize>,
) -> LocalServer {
    LocalServer::start(Arc::new(move |path, range, stream| {
        if path == "/update.json" {
            write_response(stream, "200 OK", &[], &slot.lock().unwrap().manifest);
        } else if path == "/update.sig" {
            write_response(stream, "200 OK", &[], slot.lock().unwrap().sig.as_bytes());
        } else if let Some(off) = range {
            let off_usize = off as usize;
            seen_resume.store(off_usize, Ordering::Relaxed);
            let hdr = [(
                "Content-Range",
                format!("bytes {off_usize}-{}/{}", payload.len() - 1, payload.len()),
            )];
            write_response(stream, "206 Partial Content", &hdr, &payload[off_usize..]);
        } else {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&payload[..1024]);
            let _ = stream.flush();
            first_chunk_sent.store(true, Ordering::Release);
            thread::sleep(Duration::from_millis(600));
            let _ = stream.write_all(&payload[1024..]);
        }
    }))
}

#[test]
fn cancel_mid_download_preserves_part_and_resumes_cleanly() {
    let tmp = TempDir::new("cancel");
    let keys = TestKeypair::from_seed([5u8; 32]);
    let payload: Vec<u8> = vec![b'X'; 4096];
    let sha = sha256_bytes(&payload);

    let slot = FixtureSlot::default();
    let first_chunk_sent = Arc::new(AtomicBool::new(false));
    let seen_resume = Arc::new(AtomicUsize::new(0));
    let server = start_slow_cancel_server(
        slot.clone(),
        payload.clone(),
        first_chunk_sent.clone(),
        seen_resume.clone(),
    );

    *slot.lock().unwrap() = build_signed_release(
        &server.base_url,
        "1.1.0",
        vec![("big.bin", &payload, None)],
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
    let updater = Arc::new(Updater::new(cfg).unwrap());
    assert_eq!(updater.check().state, UpdatePhase::Available);

    let dl_updater = updater.clone();
    let worker = thread::spawn(move || dl_updater.download());
    while !first_chunk_sent.load(Ordering::Acquire) {
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(Duration::from_millis(40));
    updater.cancel();

    let cancelled_st = worker.join().unwrap();
    assert_eq!(cancelled_st.state, UpdatePhase::Available);
    assert!(cancelled_st.progress.is_none());
    assert!(
        tmp.path()
            .join(".update")
            .join(format!("{sha}.part"))
            .is_file()
    );

    let resumed_st = updater.download();
    assert_eq!(resumed_st.state, UpdatePhase::Ready);
    assert!(seen_resume.load(Ordering::Relaxed) >= 1024);
}
