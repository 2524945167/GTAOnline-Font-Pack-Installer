#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Instant,
};

use rage::{
    crypto::NgKeys,
    rpf::{Archive, EntryKind},
    rsc::Ytd,
    zip::{CompressionMethod, ZipReader, ZipWriter},
};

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
    let dir = PathBuf::from(TMP_ROOT).join(format!("rz-{}", std::process::id()));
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

const NODE_YTD_SCRIPT: &str = r#"
const fs = require("fs"), zlib = require("node:zlib");
(async () => {
  const rsc7 = await import("file:///D:/AI-Outputs/Claude/GTA5-%E8%8B%B1%E6%96%87%E5%AD%97%E4%BD%93%E5%8C%85/tools/rsc7.mjs");
  const textint = await import("file:///D:/AI-Outputs/Claude/GTA5-%E8%8B%B1%E6%96%87%E5%AD%97%E4%BD%93%E5%8C%85/tools/textint.mjs");
  const [inPath, sysFlagStr, gfxFlagStr, clearTex, outPath] = process.argv.slice(1);
  const raw = fs.readFileSync(inPath);
  const sysF = Number(sysFlagStr) >>> 0, gfxF = Number(gfxFlagStr) >>> 0;
  const d = zlib.inflateRawSync(raw.subarray(16));
  const ss = rsc7.segSize(sysF), sy = d.subarray(0, ss);
  const V = 0x50000000n, ptr = o => Number(sy.readBigUInt64LE(o) - V);
  const tp = ptr(0x30), n = sy.readUInt16LE(0x38), rows = [];
  for (let i = 0; i < n; i++) {
    const t = ptr(tp + i * 8);
    const no = ptr(t + 0x28);
    const name = sy.toString("latin1", no, sy.indexOf(0, no));
    rows.push(`${name}:${sy.readUInt16LE(t + 0x18)}x${sy.readUInt16LE(t + 0x1a)}:${sy[t + 0x1f]}:${sy[t + 0x22]}`);
  }
  if (clearTex && outPath) {
    const cleared = textint.clearTextures(raw, sysF, gfxF, [clearTex]);
    fs.writeFileSync(outPath, cleared.data);
  }
  console.log(rows.join(";"));
})().catch(e => { console.error(e); process.exit(1); });
"#;

fn read_resource(archive: &Archive, path: &str) -> (Vec<u8>, u32, u32) {
    let entry_ref = archive.find(path).unwrap();
    let EntryKind::Resource {
        system, graphics, ..
    } = entry_ref.entry().kind()
    else {
        panic!("expected resource entry for {path}");
    };
    (entry_ref.read().unwrap(), system, graphics)
}

fn verify_single_ytd(label: &str, archive: &Archive, path: &str, clear_target: Option<&str>) {
    let (raw, sys_flags, gfx_flags) = read_resource(archive, path);
    let in_file = temp_file(&format!("{}.ytd", label.replace('/', "_")));
    fs::write(&in_file, &raw).unwrap();

    let t0 = Instant::now();
    let mut ytd = Ytd::parse_with_flags(&raw, sys_flags, gfx_flags).unwrap();
    let parse_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(ytd.to_bytes().unwrap(), raw);

    let rust_list = ytd
        .textures()
        .iter()
        .map(|t| {
            format!(
                "{}:{}x{}:{}:{}",
                t.name,
                t.width,
                t.height,
                t.format,
                t.mip_count()
            )
        })
        .collect::<Vec<_>>()
        .join(";");

    let sys_s = sys_flags.to_string();
    let gfx_s = gfx_flags.to_string();
    let out_file = temp_file(&format!("{}.node.clear.ytd", label.replace('/', "_")));
    let node_list = match clear_target {
        Some(tex) => run_node(
            NODE_YTD_SCRIPT,
            &[
                &in_file,
                Path::new(&sys_s),
                Path::new(&gfx_s),
                Path::new(tex),
                &out_file,
            ],
        ),
        None => run_node(
            NODE_YTD_SCRIPT,
            &[&in_file, Path::new(&sys_s), Path::new(&gfx_s)],
        ),
    };
    assert_eq!(rust_list, node_list, "YTD texture list mismatch on {label}");

    let repack_ms = clear_target
        .map(|tex_name| verify_cleared_ytd(&mut ytd, tex_name, &out_file))
        .unwrap_or(0.0);
    eprintln!(
        "PARITY_YTD {label} raw={} gfx={} textures={} parse_ms={parse_ms:.2} repack_ms={repack_ms:.2}",
        raw.len(),
        ytd.rsc().gfx().len(),
        ytd.textures().len()
    );
}

fn verify_cleared_ytd(ytd: &mut Ytd, tex_name: &str, node_file: &Path) -> f64 {
    for lv in 0..ytd.find(tex_name).unwrap().mip_count() {
        ytd.mip_bytes_mut(tex_name, lv).unwrap().fill(0);
    }
    let t1 = Instant::now();
    let rust_repacked = ytd.to_bytes().unwrap();
    let repack_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let node_repacked = fs::read(node_file).unwrap();
    assert_eq!(&rust_repacked[..16], &node_repacked[..16]);
    let r_check = Ytd::parse(&rust_repacked).unwrap();
    let n_check = Ytd::parse(&node_repacked).unwrap();
    assert_eq!(r_check.rsc().sys(), n_check.rsc().sys());
    assert_eq!(r_check.rsc().gfx(), n_check.rsc().gfx());
    repack_ms
}

#[test]
fn parity_rsc7_and_ytd_on_real_update_and_x64_samples() {
    let Some((home, game, keys)) = load_real_keys() else {
        return;
    };
    let update = Archive::open(home.join("backup").join("update.rpf"), Some(keys.clone())).unwrap();
    let x64a = Archive::open(game.join("x64a.rpf"), Some(keys)).unwrap();

    verify_single_ytd(
        "update/commonmenu.ytd",
        &update,
        "x64/textures/script_txds.rpf/commonmenu.ytd",
        Some("interaction_bgd"),
    );
    verify_single_ytd(
        "update/graphics.ytd",
        &update,
        "x64/textures/graphics.ytd",
        None,
    );
    verify_single_ytd(
        "update/fxdecal.ytd",
        &update,
        "x64/textures/fxdecal.ytd",
        Some("fxdecal_glass"),
    );
    verify_single_ytd(
        "x64a/analogueoverlay.ytd",
        &x64a,
        "textures/analogueoverlay.ytd",
        None,
    );
    verify_single_ytd("x64a/blips.ytd", &x64a, "textures/blips.ytd", None);
}

const NODE_ZIP_READ_SCRIPT: &str = r#"
const fs = require("fs"), zlib = require("node:zlib");
const [zipPath] = process.argv.slice(1);
const fd = fs.openSync(zipPath, "r");
const readAt = (o, n) => { const b = Buffer.alloc(n); fs.readSync(fd, b, 0, n, o); return b; };
const size = fs.fstatSync(fd).size;
const tail = readAt(Math.max(0, size - 65558), Math.min(size, 65558));
const eocd = tail.lastIndexOf(Buffer.from([80, 75, 5, 6]));
if (eocd < 0) throw new Error("no EOCD");
const count = tail.readUInt16LE(eocd + 10), cdSize = tail.readUInt32LE(eocd + 12), cdOff = tail.readUInt32LE(eocd + 16);
const cd = readAt(cdOff, cdSize);
const names = [];
for (let y = 0, i = 0; i < count; i++) {
  if (cd.readUInt32LE(y) !== 33639248) throw new Error("bad CDH");
  const nl = cd.readUInt16LE(y + 28), el = cd.readUInt16LE(y + 30), cl = cd.readUInt16LE(y + 32);
  const k = cd.readUInt32LE(y + 42), lfh = readAt(k, 30);
  const name = cd.toString("utf8", y + 46, y + 46 + nl);
  const method = cd.readUInt16LE(y + 10), crc = cd.readUInt32LE(y + 16), csize = cd.readUInt32LE(y + 20), usize = cd.readUInt32LE(y + 24);
  const dataOff = k + 30 + lfh.readUInt16LE(26) + lfh.readUInt16LE(28);
  const raw = readAt(dataOff, csize);
  const out = method === 8 ? zlib.inflateRawSync(raw) : raw;
  if (out.length !== usize || zlib.crc32(out) !== crc) throw new Error(`verify failed for ${name}`);
  if (name === "kit.json") {
    const kit = JSON.parse(out.toString("utf8"));
    if (kit.id !== "parity-kit") throw new Error("kit.json mismatch");
  }
  names.push(`${name}:${usize}`);
  y += 46 + nl + el + cl;
}
fs.closeSync(fd);
console.log(names.join(","));
"#;

#[test]
fn parity_zip_with_node_importer_and_large_stream_timing() {
    let zip_path = temp_file("parity-sample.gtakit");
    let big_len = 8 * 1024 * 1024usize;
    let big_payload: Vec<u8> = (0..big_len).map(|i| ((i * 31) & 0xff) as u8).collect();
    let kit_json = r#"{"id":"parity-kit","name":"测试包","version":1,"config":{}}"#.as_bytes();

    let t0 = Instant::now();
    let mut writer = ZipWriter::create(&zip_path).unwrap();
    writer
        .write_entry("kit.json", CompressionMethod::Deflate, kit_json)
        .unwrap();
    writer
        .write_entry("data/", CompressionMethod::Stored, &[])
        .unwrap();
    writer
        .write_entry("data/large.bin", CompressionMethod::Stored, &big_payload)
        .unwrap();
    writer.finish().unwrap();
    let write_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let node_out = run_node(NODE_ZIP_READ_SCRIPT, &[&zip_path]);
    assert_eq!(
        node_out,
        format!(
            "kit.json:{},data/:0,data/large.bin:{big_len}",
            kit_json.len()
        )
    );

    let t1 = Instant::now();
    let mut reader = ZipReader::open(&zip_path).unwrap();
    let large_entry = reader.find("data/large.bin").unwrap().clone();
    let mut sink = std::io::sink();
    let streamed = reader.extract_to(&large_entry, &mut sink).unwrap();
    let read_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(streamed, big_len as u64);

    if let Some(gtakit) = env_path("RUST_GTAKIT", r"D:\03_Installers\安装器\sample.gtakit") {
        let mut r = ZipReader::open(&gtakit).unwrap();
        for e in r.entries().to_vec() {
            let mut s = std::io::sink();
            r.extract_to(&e, &mut s).unwrap();
        }
    }
    eprintln!(
        "PARITY_ZIP_STREAM bytes={big_len} write_ms={write_ms:.2} stream_verify_ms={read_ms:.2}"
    );
}
