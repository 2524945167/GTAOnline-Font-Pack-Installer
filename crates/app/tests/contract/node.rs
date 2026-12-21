//! The frozen Node installer as the reference: `cli.cjs --serve` on a test home, spoken to over
//! plain HTTP, with its event stream recorded.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::Value;

pub type Events = Arc<Mutex<Vec<(String, Value)>>>;

pub struct Node {
    child: Child,
    port: u16,
    pub events: Events,
}

impl Node {
    pub fn start(cli: &Path, home: &Path, container: &Path, port: u16, dev_out: &Path) -> Node {
        let mut child = Command::new("node")
            .arg(cli)
            .arg(home)
            .arg(container)
            .args(["--serve", &port.to_string()])
            .env("FONTPACK_DEV_OUT", dev_out)
            .env("RECODE_UPDATE_BASE", "http://127.0.0.1:9/")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert!(
            line.contains(&format!("127.0.0.1:{port}")),
            "node did not start: {line}"
        );
        let events = Events::default();
        listen(port, Arc::clone(&events));
        Node {
            child,
            port,
            events,
        }
    }

    pub fn get(&self, route: &str) -> Result<Value, String> {
        self.request("GET", route, "application/json", b"")
    }

    pub fn post(&self, route: &str, body: &Value) -> Result<Value, String> {
        self.request(
            "POST",
            route,
            "application/json",
            body.to_string().as_bytes(),
        )
    }

    pub fn upload(&self, bytes: &[u8]) -> Result<Value, String> {
        self.request("POST", "/api/kit/upload", "application/octet-stream", bytes)
    }

    fn request(&self, method: &str, route: &str, kind: &str, body: &[u8]) -> Result<Value, String> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let port = self.port;
        let head = format!(
            "{method} {route} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nx-token: dev\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let headers = String::from_utf8_lossy(&raw[..split]).to_lowercase();
        let mut payload = raw[split + 4..].to_vec();
        if headers.contains("transfer-encoding: chunked") {
            payload = dechunk(&payload);
        }
        let status: u16 = headers.split(' ').nth(1).unwrap().parse().unwrap();
        let value: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
        if status == 200 {
            Ok(value)
        } else {
            Err(value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned())
        }
    }

    /// Polls the state until the running job ends; returns the final state.
    pub fn wait_job(&self) -> Value {
        let start = Instant::now();
        loop {
            // Node lists `<kit>.importing` next to the old kit while it imports and reports a
            // duplicate kit id until the rename; ask again.
            let Ok(state) = self.get("/api/state") else {
                std::thread::sleep(Duration::from_millis(300));
                continue;
            };
            if state["job"]["status"] != "running" || start.elapsed() > Duration::from_secs(600) {
                return state;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(end) = data.windows(2).position(|w| w == b"\r\n") {
        let size =
            usize::from_str_radix(String::from_utf8_lossy(&data[..end]).trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        out.extend_from_slice(&data[end + 2..end + 2 + size]);
        data = &data[end + 4 + size..];
    }
    out
}

/// Records `event:`/`data:` pairs from `/api/events`; chunk-size lines are skipped.
fn listen(port: u16, events: Events) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let head =
        format!("GET /api/events?t=dev HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nx-token: dev\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    std::thread::spawn(move || {
        let mut name = String::new();
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { return };
            if let Some(event) = line.strip_prefix("event: ") {
                name = event.trim().to_owned();
            } else if let Some(data) = line.strip_prefix("data: ")
                && let Ok(value) = serde_json::from_str(data.trim())
            {
                events
                    .lock()
                    .unwrap()
                    .push((std::mem::take(&mut name), value));
            }
        }
    });
}
