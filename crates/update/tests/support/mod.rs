#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signer, SigningKey};
use update::{
    Manifest, ManifestFile, RestartLauncher, UpdateConfig, encode_spki_public_key, sha256_bytes,
};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Isolated temporary workspace under `D:\AI-Outputs\_tmp\rust-update\`.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(r"D:\AI-Outputs\_tmp\rust-update")
            .join(format!("{tag}-{}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Mock restart launcher that records invoked EXE paths without spawning external processes.
#[derive(Default)]
pub struct MockLauncher {
    pub launched: Mutex<Vec<PathBuf>>,
    pub blocked: bool,
}

impl RestartLauncher for MockLauncher {
    fn launch_restart(&self, gui_exe: &Path) -> bool {
        self.launched.lock().unwrap().push(gui_exe.to_path_buf());
        !self.blocked
    }
}

/// Deterministic test-only Ed25519 keypair (never touches any real user key).
pub struct TestKeypair {
    signing: SigningKey,
    pub public_b64: String,
}

impl TestKeypair {
    pub fn from_seed(seed: [u8; 32]) -> Self {
        let signing = SigningKey::from_bytes(&seed);
        let public_b64 = encode_spki_public_key(signing.verifying_key().as_bytes());
        Self {
            signing,
            public_b64,
        }
    }

    pub fn sign_b64(&self, data: &[u8]) -> String {
        B64.encode(self.signing.sign(data).to_bytes())
    }
}

pub fn make_test_config(
    home: &Path,
    gui_exe: Option<PathBuf>,
    base_url: String,
    public_key_b64: String,
    launcher: Arc<MockLauncher>,
) -> UpdateConfig {
    let mut cfg = UpdateConfig::new(home, gui_exe);
    cfg.current_version = "1.0.0".to_string();
    cfg.base_url = Some(base_url);
    cfg.public_key_b64 = public_key_b64;
    cfg.retry_delays = vec![Duration::from_millis(20), Duration::from_millis(20)];
    cfg.connect_timeout = Duration::from_secs(5);
    cfg.idle_timeout = Duration::from_secs(5);
    cfg.progress_interval = Duration::from_millis(20);
    cfg.restart_launcher = Some(launcher);
    cfg
}

#[derive(Default)]
pub struct ReleaseFixture {
    pub manifest: Vec<u8>,
    pub sig: String,
    pub blobs: HashMap<String, Vec<u8>>,
}

pub type FixtureSlot = Arc<Mutex<ReleaseFixture>>;

pub fn build_signed_release(
    base_url: &str,
    version: &str,
    files: Vec<(&str, &[u8], Option<&str>)>,
    remove: Vec<&str>,
    keys: &TestKeypair,
) -> ReleaseFixture {
    let mut blobs = HashMap::new();
    let mut manifest_files = Vec::new();
    for (rel, data, role) in files {
        let sha = sha256_bytes(data);
        blobs.insert(sha.clone(), data.to_vec());
        manifest_files.push(ManifestFile {
            path: rel.to_string(),
            sha256: sha.clone(),
            size: data.len() as u64,
            url: format!("{base_url}blobs/{sha}"),
            role: role.map(str::to_string),
        });
    }
    let manifest = Manifest {
        app: "RECODE".to_string(),
        version: version.to_string(),
        tag: Some(format!("v{version}")),
        date: Some("2026-12-03T00:00:00Z".to_string()),
        required: false,
        notes: BTreeMap::from([("zh_CN".to_string(), vec!["测试更新".to_string()])]),
        files: manifest_files,
        remove: remove.into_iter().map(str::to_string).collect(),
    };
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    let sig = keys.sign_b64(&manifest_bytes);
    ReleaseFixture {
        manifest: manifest_bytes,
        sig,
        blobs,
    }
}

pub fn serve_standard_fixture(slot: FixtureSlot, blob_hits: Arc<AtomicUsize>) -> LocalServer {
    LocalServer::start(Arc::new(move |path, _, stream| {
        let guard = slot.lock().unwrap();
        if path == "/update.json" {
            write_response(stream, "200 OK", &[], &guard.manifest);
        } else if path == "/update.sig" {
            write_response(stream, "200 OK", &[], guard.sig.as_bytes());
        } else if let Some(sha) = path.strip_prefix("/blobs/")
            && let Some(data) = guard.blobs.get(sha)
        {
            blob_hits.fetch_add(1, Ordering::Relaxed);
            write_response(stream, "200 OK", &[], data);
        } else {
            write_response(stream, "404 Not Found", &[], b"not found");
        }
    }))
}

pub type Handler = Arc<dyn Fn(&str, Option<u64>, &mut TcpStream) + Send + Sync>;

/// Minimal std-only local HTTP server for deterministic integration testing.
pub struct LocalServer {
    pub base_url: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl LocalServer {
    pub fn start(handler: Handler) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();

        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let h = handler.clone();
                        thread::spawn(move || {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            if let Some((path, range)) = parse_http_request(&stream) {
                                h(&path, range, &mut stream);
                            }
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://{addr}/"),
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn parse_http_request(stream: &TcpStream) -> Option<(String, Option<u64>)> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    if reader.read_line(&mut first).ok()? == 0 {
        return None;
    }
    let path = first.split_whitespace().nth(1)?.to_string();
    let mut range_start = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.eq_ignore_ascii_case("range")
            && let Some(rest) = v.trim().strip_prefix("bytes=")
            && let Some((start, _)) = rest.split_once('-')
        {
            range_start = start.parse::<u64>().ok();
        }
    }
    Some((path, range_start))
}

pub fn write_response(
    stream: &mut TcpStream,
    status: &str,
    extra_headers: &[(&str, String)],
    body: &[u8],
) {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}
