//! Contract test: every command against the same route of the frozen Node installer, each side on
//! its own copy of the test home and game. Runs only when `RUST_CONTRACT_DIR` is set; see
//! `docs/04-前端命令契约.md` §6 for the layout it expects.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

#[path = "contract/compare.rs"]
mod compare;
#[path = "contract/node.rs"]
mod node;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use app::backend::{Backend, Host, Options, Reply};
use node::Node;
use serde_json::{Value, json, value::RawValue};

/// Differences by design: Node reports its temporary build folder as the install result, which the
/// window only shows in Node's test mode; the Rust app has no such folder.
const INTENDED: [&str; 1] = ["install(state).job.result:"];

#[derive(Default)]
struct Recorder(Mutex<Vec<(String, Value)>>);

impl Host for Recorder {
    fn emit(&self, event: &str, payload: Box<RawValue>) {
        let value = serde_json::from_str(payload.get()).unwrap_or(Value::Null);
        self.0.lock().unwrap().push((event.to_owned(), value));
    }
    fn pick_file(&self, _: &str, _: &str, _: &[&str], _: Option<&Path>) -> Option<PathBuf> {
        None
    }
    fn open_path(&self, _: &Path) {}
    fn open_url(&self, _: &str) {}
    fn quit(&self) {}
}

struct Sides {
    node: Node,
    rust: Arc<Backend>,
    host: Arc<Recorder>,
    root: PathBuf,
    diffs: Vec<String>,
}

impl Sides {
    fn check(&mut self, name: &str, node: Result<Value, String>, rust: Reply) {
        let rust = rust.map(|raw| serde_json::from_str::<Value>(raw.get()).unwrap());
        let (node, rust) = (self.wrap(node, "node"), self.wrap(rust, "rust"));
        let before = self.diffs.len();
        compare::diff(&node, &rust, name, &mut self.diffs);
        let found = self.diffs.len() - before;
        println!(
            "{} {name}{}",
            if found == 0 { "PASS" } else { "DIFF" },
            if found == 0 {
                String::new()
            } else {
                format!(" ({found})")
            }
        );
    }

    fn wrap(&self, reply: Result<Value, String>, side: &str) -> Value {
        let dir = self
            .root
            .join(side)
            .display()
            .to_string()
            .replace('/', "\\");
        let (home, game) = (format!(r"{dir}\home"), format!(r"{dir}\game"));
        let dirs = [(game.as_str(), "<game>"), (home.as_str(), "<home>")];
        match reply {
            Ok(mut value) => {
                if let Some(object) = value.as_object_mut() {
                    object.remove("verifyGameFiles");
                    object.remove("backupCustom");
                    object.remove("license");
                    object.remove("locked");
                }
                compare::normalize(&value, &dirs)
            }
            Err(error) => json!({ "error": compare::normalize(&Value::String(error), &dirs) }),
        }
    }

    fn rust_wait_job(&self) -> Reply {
        let start = Instant::now();
        loop {
            let state = self.rust.state().unwrap();
            let value: Value = serde_json::from_str(state.get()).unwrap();
            if value["job"]["status"] != "running" || start.elapsed() > Duration::from_secs(600) {
                return Ok(state);
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn event_names(&self) -> (Vec<String>, Vec<String>) {
        let squash = |events: &[(String, Value)]| {
            let mut names: Vec<String> = events
                .iter()
                .map(|(n, _)| n.clone())
                .filter(|n| n != "update")
                .collect();
            names.dedup();
            names
        };
        let node = squash(&std::mem::take(&mut *self.node.events.lock().unwrap()));
        let rust = squash(&std::mem::take(&mut *self.host.0.lock().unwrap()));
        (node, rust)
    }
}

#[test]
fn commands_match_node() {
    let Some(root) = std::env::var_os("RUST_CONTRACT_DIR").map(PathBuf::from) else {
        eprintln!("skipped: RUST_CONTRACT_DIR is not set");
        return;
    };
    let container = PathBuf::from(std::env::var_os("RUST_CONTRACT_CONTAINER").unwrap());
    let cli = PathBuf::from(std::env::var_os("RUST_CONTRACT_NODE_CLI").unwrap());
    let node = Node::start(
        &cli,
        &root.join("node/home"),
        &container,
        8813,
        &root.join("installer-dev.cjs"),
    );
    let host = Arc::new(Recorder::default());
    let options = Options {
        home: root.join("rust/home"),
        gui_exe: None,
        key_container: Some(container),
        vanilla_dir: None,
        open_file: None,
        check_updates: false,
    };
    let rust = Backend::new(options, host.clone());
    let mut sides = Sides {
        node,
        rust,
        host,
        root: root.clone(),
        diffs: Vec::new(),
    };
    wait_exe_check(&sides);
    read_only(&mut sides);
    kits(&mut sides, &root.join("fixtures"));
    install_and_restore(&mut sides);
    for line in &sides.diffs {
        println!("  {line}");
    }
    let unexpected: Vec<&String> = sides
        .diffs
        .iter()
        .filter(|line| !INTENDED.iter().any(|path| line.starts_with(path)))
        .collect();
    assert!(unexpected.is_empty(), "{} differences", unexpected.len());
}

/// Both sides hash `GTA5_Enhanced.exe` in the background after the first state request.
fn wait_exe_check(s: &Sides) {
    let start = Instant::now();
    let exe = |state: Value| state["game"]["exe"] == "checking";
    while start.elapsed() < Duration::from_secs(120)
        && (exe(s.node.get("/api/state").unwrap())
            || exe(serde_json::from_str(s.rust.state().unwrap().get()).unwrap()))
    {
        std::thread::sleep(Duration::from_millis(500));
    }
    s.event_names();
}

fn read_only(s: &mut Sides) {
    s.check("state", s.node.get("/api/state"), s.rust.state());
    let body = json!({ "language": "zh_CN" });
    s.check(
        "settings",
        s.node.post("/api/settings", &body),
        s.rust.settings(&body),
    );
    let bad = json!({ "language": "xx" });
    s.check(
        "settings(bad)",
        s.node.post("/api/settings", &bad),
        s.rust.settings(&bad),
    );
    for (file, text) in [
        ("font_lib_chinesesimp_pc.gfx", "前往洛圣都国际机场。"),
        ("font_lib_efigs_pc.gfx", "Go to the airport."),
    ] {
        let body = json!({ "kit": "base", "file": file, "face": "Chalet-LondonNineteenSixty", "text": text });
        s.check(
            &format!("glyphs({file})"),
            s.node.post("/api/glyphs", &body),
            s.rust.glyphs(&body),
        );
    }
    let bad = json!({ "kit": "base", "file": "../x.gfx", "face": "a", "text": "b" });
    s.check(
        "glyphs(bad)",
        s.node.post("/api/glyphs", &bad),
        s.rust.glyphs(&bad),
    );
    s.check("vehicles", s.node.get("/api/vehicles"), s.rust.vehicles());
    s.check(
        "vehicle_appearance",
        s.node.get("/api/vehicle-appearance"),
        s.rust.vehicle_appearance(),
    );
    s.check(
        "font_custom_catalog",
        s.node.get("/api/font-custom/catalog"),
        s.rust.font_custom_catalog(),
    );
    let body = json!({ "x": 1 });
    s.check(
        "font_custom_import(bad)",
        s.node.post("/api/font-custom/import", &body),
        s.rust.font_custom_import(&body),
    );
    update(s);
    s.check(
        "job_clear",
        s.node.post("/api/job/clear", &json!({})),
        s.rust.job_clear(),
    );
    s.event_names();
}

/// The update state checks the network on the Node side, so only its identity is compared.
fn update(s: &mut Sides) {
    let node_update = s
        .node
        .get("/api/update")
        .map(|v| json!({ "current": v["current"], "repo": v["repo"] }));
    let rust_update = s.rust.update_state().map(|raw| {
        let v: Value = serde_json::from_str(raw.get()).unwrap();
        serde_json::value::to_raw_value(&json!({ "current": v["current"], "repo": v["repo"] }))
            .unwrap()
    });
    s.check("update", node_update, rust_update);
}

fn kits(s: &mut Sides, fixtures: &Path) {
    s.check(
        "kit_import(none)",
        s.node.post("/api/kit/import", &json!({})),
        s.rust.kit_import(),
    );
    let bytes = std::fs::read(fixtures.join("parity.gtakit")).unwrap();
    s.check(
        "kit_upload",
        s.node.upload(&bytes),
        s.rust.kit_upload(&bytes),
    );
    s.check(
        "kit_discard",
        s.node.post("/api/kit/discard", &json!({})),
        s.rust.kit_discard(),
    );
    s.check(
        "kit_upload(again)",
        s.node.upload(&bytes),
        s.rust.kit_upload(&bytes),
    );
    s.check(
        "kit_import",
        s.node.post("/api/kit/import", &json!({})),
        s.rust.kit_import(),
    );
    s.check("kit_import(job)", Ok(s.node.wait_job()), s.rust_wait_job());
    let (node, rust) = s.event_names();
    println!("events node={node:?} rust={rust:?}");
    let clash = std::fs::read(fixtures.join("clash.gtakit")).unwrap();
    let rejected = s.rust.kit_upload(&clash);
    println!(
        "rust kit_upload(clash) -> {:?}",
        rejected.as_ref().map(|r| r.get().to_owned())
    );
    assert!(
        rejected.is_err(),
        "a package whose parameter id clashes must be rejected"
    );
}

fn install_and_restore(s: &mut Sides) {
    let state = s.node.get("/api/state").unwrap();
    let body = json!({ "kits": state["selection"], "params": state["params"] });
    println!("install kits {}", state["selection"]);
    s.check(
        "install",
        s.node.post("/api/install", &body),
        s.rust.install(&body),
    );
    let (node_done, rust_done) = (s.node.wait_job(), s.rust_wait_job());
    s.check("install(state)", Ok(node_done), rust_done);
    let (node, rust) = s.event_names();
    println!("events node={node:?} rust={rust:?}");
    s.check(
        "font_custom_catalog(after)",
        s.node.get("/api/font-custom/catalog"),
        s.rust.font_custom_catalog(),
    );
    let catalog = s.node.get("/api/font-custom/catalog").unwrap();
    let (position, lang) = (&catalog["positions"][0]["id"], &catalog["platforms"][0]);
    let glyphs = json!({ "position": position, "lang": lang, "source": "vanilla", "text": "前往机场 Airport" });
    s.check(
        "font_custom_glyphs",
        s.node.post("/api/font-custom/glyphs", &glyphs),
        s.rust.font_custom_glyphs(&glyphs),
    );
    let plan = json!({ "font_custom": { "schemaVersion": 1, "positions": {} } });
    s.check(
        "font_custom_plan",
        s.node.post("/api/font-custom/plan", &plan),
        s.rust.font_custom_plan(&plan),
    );
    s.check(
        "restore",
        s.node.post("/api/restore", &json!({})),
        s.rust.restore(),
    );
    let (node_done, rust_done) = (s.node.wait_job(), s.rust_wait_job());
    s.check("restore(state)", Ok(node_done), rust_done);
    let (node, rust) = s.event_names();
    println!("events node={node:?} rust={rust:?}");
}
