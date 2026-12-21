#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Instant,
};

use rage::{crypto::NgKeys, gxt2::Gxt2, pso::Pso, rpf::Archive};

const TMP_ROOT: &str = r"D:\AI-Outputs\_tmp\rust-rage-formats";

fn env_path(var: &str, default: &str) -> Option<PathBuf> {
    let p = env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default));
    p.exists().then_some(p)
}

fn load_real_keys() -> Option<(PathBuf, PathBuf, Arc<NgKeys>)> {
    let home = env_path("RUST_REAL_INSTALLER_HOME", r"D:\03_Installers\安装器")?;
    let game = env_path(
        "RUST_GAME",
        r"E:\SteamLibrary\steamapps\common\Grand Theft Auto V Enhanced",
    )?;
    let keys = NgKeys::from_container(home.join("GTA5增强版字体包安装器.exe")).ok()?;
    Some((home, game, Arc::new(keys)))
}

fn temp_file(name: &str) -> PathBuf {
    let dir = PathBuf::from(TMP_ROOT).join(format!("pg-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn run_node(script: &str, args: &[&Path]) -> String {
    let mut cmd = Command::new("node");
    cmd.args(["-e", script]);
    for a in args {
        cmd.arg(a);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

const NODE_PSO_SCRIPT: &str = r#"
const fs = require("fs");
(async () => {
  const pso = await import("file:///D:/AI-Outputs/Claude/GTA5-%E8%8B%B1%E6%96%87%E5%AD%97%E4%BD%93%E5%8C%85/tools/pso.mjs");
  const [inPath, setPath, mulPath] = process.argv.slice(1);
  const raw = fs.readFileSync(inPath);
  const parsed = pso.parsePso(raw);
  const summary = `${Object.keys(parsed.sec).length}|${parsed.blocks.length}|${parsed.structs.size}|${parsed.root}`;
  if (setPath && mulPath) {
    const s = pso.setFloats(raw, "CExplosionTagData", { camShake: 0 });
    const m = pso.mulFloats(raw, "CExplosionTagData", { camShake: 0.5 });
    fs.writeFileSync(setPath, s.data);
    fs.writeFileSync(mulPath, m.data);
    console.log(`${summary}|${s.items}|${m.items}`);
  } else {
    console.log(summary);
  }
})().catch(e => { console.error(e); process.exit(1); });
"#;

#[test]
fn parity_pso_explosion_edit_and_large_ymts() {
    let Some((home, game, keys)) = load_real_keys() else {
        return;
    };
    let update = Archive::open(home.join("backup").join("update.rpf"), Some(keys.clone())).unwrap();
    let x64a = Archive::open(game.join("x64a.rpf"), Some(keys)).unwrap();

    verify_explosion_pso(&update);
    for (label, raw) in [
        (
            "update/carcols.ymt",
            update.read("x64/data/carcols.ymt").unwrap(),
        ),
        (
            "update/mapdatacullboxes.ymt",
            update.read("x64/data/mapdatacullboxes.ymt").unwrap(),
        ),
        ("x64a/carcols.ymt", x64a.read("data/carcols.ymt").unwrap()),
    ] {
        let f = temp_file(&label.replace('/', "_"));
        fs::write(&f, &raw).unwrap();
        let t0 = Instant::now();
        let parsed = Pso::parse(&raw).unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(parsed.as_bytes(), raw.as_slice());
        let expected = run_node(NODE_PSO_SCRIPT, &[&f]);
        let actual = format!(
            "{}|{}|{}|{}",
            parsed.sections().len(),
            parsed.blocks().len(),
            parsed.structs().len(),
            parsed.root_block()
        );
        assert_eq!(actual, expected, "PSO parse mismatch on {label}");
        eprintln!(
            "PARITY_PSO {label} bytes={} parse_ms={ms:.3} summary={actual}",
            raw.len()
        );
    }
}

fn verify_explosion_pso(update: &Archive) {
    let exp_raw = update.read("x64/data/metadata/explosion.ymt").unwrap();
    let exp_in = temp_file("explosion.ymt");
    let exp_node_set = temp_file("explosion.node.set.ymt");
    let exp_node_mul = temp_file("explosion.node.mul.ymt");
    fs::write(&exp_in, &exp_raw).unwrap();

    let node_out = run_node(NODE_PSO_SCRIPT, &[&exp_in, &exp_node_set, &exp_node_mul]);
    let doc = Pso::parse(&exp_raw).unwrap();
    assert_eq!(doc.as_bytes(), exp_raw.as_slice());

    let mut set_doc = doc.clone();
    let set_items = set_doc
        .set_floats("CExplosionTagData", &[("camShake", 0.0)])
        .unwrap();
    assert_eq!(
        set_doc.as_bytes(),
        fs::read(&exp_node_set).unwrap().as_slice()
    );

    let mut mul_doc = doc.clone();
    let mul_items = mul_doc
        .mul_floats("CExplosionTagData", &[("camShake", 0.5)])
        .unwrap();
    assert_eq!(
        mul_doc.as_bytes(),
        fs::read(&exp_node_mul).unwrap().as_slice()
    );
    let rust_summary = format!(
        "{}|{}|{}|{}|{set_items}|{mul_items}",
        doc.sections().len(),
        doc.blocks().len(),
        doc.structs().len(),
        doc.root_block()
    );
    assert_eq!(rust_summary, node_out);
    eprintln!(
        "PARITY_PSO update/explosion.ymt bytes={} set_items={set_items} mul_items={mul_items} byte_exact=true",
        exp_raw.len()
    );
}

const NODE_GXT2_SCRIPT: &str = r#"
const fs = require("fs");
function joaat(s) {
  let h = 0;
  for (const c of Buffer.from(s.toLowerCase(), "latin1")) {
    h = (h + c) >>> 0; h = (h + (h << 10)) >>> 0; h = (h ^ (h >>> 6)) >>> 0;
  }
  h = (h + (h << 3)) >>> 0; h = (h ^ (h >>> 11)) >>> 0; return (h + (h << 15)) >>> 0;
}
const [inPath, outPath] = process.argv.slice(1);
const l = fs.readFileSync(inPath);
const f = l.readUInt32LE(4);
const c = new Map();
for (let v = 0; v < f; v++) {
  const x = l.readUInt32LE(12 + v * 8);
  c.set(l.readUInt32LE(8 + v * 8), l.subarray(x, l.indexOf(0, x)));
}
const origCount = c.size;
c.set(joaat("FM_COR_AMMO_2INT"), Buffer.from("~1~/~1~", "utf8"));
c.set(joaat("RUST_PARITY_TEST_KEY"), Buffer.from("中文测试123", "utf8"));
const u = [...c.keys()].sort((a, b) => a - b);
const d = Buffer.alloc(16 + u.length * 8);
const h = [];
let y = d.length;
d.write("2TXG", 0, "latin1");
d.writeUInt32LE(u.length, 4);
u.forEach((v, i) => {
  d.writeUInt32LE(v, 8 + i * 8);
  d.writeUInt32LE(y, 12 + i * 8);
  h.push(c.get(v), Buffer.alloc(1));
  y += c.get(v).length + 1;
});
d.write("2TXG", 8 + u.length * 8, "latin1");
d.writeUInt32LE(y, 12 + u.length * 8);
fs.writeFileSync(outPath, Buffer.concat([d, ...h]));
console.log(`${origCount}|${u.length}`);
"#;

#[test]
fn parity_gxt2_on_real_update_and_x64_samples() {
    let Some((home, game, keys)) = load_real_keys() else {
        return;
    };
    let update = Archive::open(home.join("backup").join("update.rpf"), Some(keys.clone())).unwrap();
    let x64b = Archive::open(game.join("x64b.rpf"), Some(keys)).unwrap();

    for (label, raw) in [
        (
            "update/mpbiker_global.gxt2",
            update
                .read("dlc_patch/mpbiker/x64/data/lang/chinesesimpdlc.rpf/global.gxt2")
                .unwrap(),
        ),
        (
            "x64b/chinese_global.gxt2",
            x64b.read("data/lang/chinese_rel.rpf/global.gxt2").unwrap(),
        ),
        (
            "x64b/american_global.gxt2",
            x64b.read("data/lang/american_rel.rpf/global.gxt2").unwrap(),
        ),
    ] {
        let in_file = temp_file(&format!("{}.in", label.replace('/', "_")));
        let node_out = temp_file(&format!("{}.node.out", label.replace('/', "_")));
        fs::write(&in_file, &raw).unwrap();

        let t0 = Instant::now();
        let mut table = Gxt2::parse(&raw).unwrap();
        let parse_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let orig_count = table.len();
        assert_eq!(table.to_bytes().unwrap(), raw);

        table.set("FM_COR_AMMO_2INT", "~1~/~1~").unwrap();
        table.set("RUST_PARITY_TEST_KEY", "中文测试123").unwrap();
        let t1 = Instant::now();
        let rust_bytes = table.to_bytes().unwrap();
        let rebuild_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let node_counts = run_node(NODE_GXT2_SCRIPT, &[&in_file, &node_out]);
        assert_eq!(node_counts, format!("{orig_count}|{}", table.len()));
        assert_eq!(rust_bytes, fs::read(&node_out).unwrap());
        eprintln!(
            "PARITY_GXT2 {label} bytes={} keys={orig_count}->{} parse_ms={parse_ms:.3} rebuild_ms={rebuild_ms:.3}",
            raw.len(),
            table.len()
        );
    }
}
