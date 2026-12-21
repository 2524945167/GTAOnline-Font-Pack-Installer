#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use fontkit::{BBox, FontFace, FontScaleConfig, GlyphTransform, contours_to_svg_path};
use serde_json::Value;

const NODE_REPO_DEFAULT: &str = r"D:\AI-Outputs\Claude\GTA5-英文字体包";

const ORACLE_TEMPLATE: &str = r#"
import fs from "node:fs";
import { loadTtf } from "__TTF_URL__";
import { inspectFont, platforms } from "__FC_URL__";
const file = __FONT_JSON__;
const sample = __SAMPLE_JSON__;
const info = inspectFont(fs.readFileSync(file));
const font = loadTtf(file);
const index = new Map(font.glyphs.map(g => [g.code, g]));
const samples = ["Mission complete", "任务完成，洛圣都", "任務完成，洛聖都", "ミッション完了", "임무 완료"];
const blankAllowed = code => /\s/u.test(String.fromCharCode(code)) || code < 32 || (code >= 0x7f && code <= 0x9f) || (code >= 0xe000 && code <= 0xf8ff) || (code >= 0x200b && code <= 0x200f) || code === 0x00ad || code === 0xfeff;
const hasGlyph = code => { const g = index.get(code); if (!g) return false; if (blankAllowed(code)) return true; return font.shape(g).contours.length > 0; };
const coverage = platforms.map((lang, i) => {
  const s = samples[i] + " 0123456789";
  return { lang, sample: s, missing: [...new Set([...s])].filter(c => !hasGlyph(c.codePointAt(0))) };
});
const glyphs = {};
for (const ch of [...new Set([...sample])]) {
  const g = index.get(ch.codePointAt(0));
  if (!g) continue;
  const sh = font.shape(g);
  const pts = sh.contours.flatMap(c => [c.m, ...c.seg.map(s => s.slice(-2))]);
  const bbox = pts.length ? [Math.min(...pts.map(p => p[0])), Math.min(...pts.map(p => p[1])), Math.max(...pts.map(p => p[0])), Math.max(...pts.map(p => p[1]))] : null;
  const svg = sh.contours.map(({ m, seg }) => "M" + m.join(" ") + seg.map(([cmd, ...p]) => cmd + p.join(" ")).join("") + "Z").join("");
  glyphs[ch] = { adv: g.adv, contours: sh.contours.length, pts: pts.length, bbox, svg };
}
console.log(JSON.stringify({ ...info, glyphCount: info.glyphs, name: font.name, bmpGlyphs: font.glyphs.length, asc: font.asc, desc: font.desc, lead: font.lead, coverage, samples: glyphs }));
"#;

fn node_repo() -> Option<PathBuf> {
    let dir = env::var_os("RUST_ORACLE_NODE_REPO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(NODE_REPO_DEFAULT));
    dir.join("tools").join("ttf.mjs").is_file().then_some(dir)
}

fn file_url(path: &Path) -> String {
    format!("file:///{}", path.to_string_lossy().replace('\\', "/"))
}

fn run_node_oracle(repo: &Path, font_path: &Path, sample: &str) -> Value {
    let font_str = font_path.to_string_lossy().replace('\\', "/");
    let script = ORACLE_TEMPLATE
        .replace("__TTF_URL__", &file_url(&repo.join("tools/ttf.mjs")))
        .replace(
            "__FC_URL__",
            &file_url(&repo.join("installer-1914/src/font-custom-1914.mjs")),
        )
        .replace("__FONT_JSON__", &serde_json::to_string(&font_str).unwrap())
        .replace("__SAMPLE_JSON__", &serde_json::to_string(sample).unwrap());

    let out = Command::new("node")
        .args(["--input-type=module", "-e", &script])
        .output()
        .expect("node executable must be available for parity tests");
    assert!(
        out.status.success(),
        "node oracle failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn assert_bbox_within(rust: Option<BBox>, node: &Value, tol: i32, ctx: &str) {
    if node.is_null() {
        assert_eq!(rust, None, "{ctx}: expected empty bbox");
        return;
    }
    let arr = node.as_array().unwrap();
    let r = rust.expect(ctx);
    let expected = [
        arr[0].as_i64().unwrap() as i32,
        arr[1].as_i64().unwrap() as i32,
        arr[2].as_i64().unwrap() as i32,
        arr[3].as_i64().unwrap() as i32,
    ];
    assert!(
        (r.min_x - expected[0]).abs() <= tol
            && (r.min_y - expected[1]).abs() <= tol
            && (r.max_x - expected[2]).abs() <= tol
            && (r.max_y - expected[3]).abs() <= tol,
        "{ctx}: bbox mismatch rust={r:?} node={expected:?} (tol={tol})"
    );
}

fn verify_font_parity(repo: &Path, path: &Path, sample: &str) {
    let path_str = path.to_string_lossy();
    let oracle = run_node_oracle(repo, path, sample);
    let face = FontFace::from_file(path).unwrap();
    let meta = face.metadata();

    assert_eq!(meta.font_type.as_str(), oracle["type"].as_str().unwrap());
    assert_eq!(meta.fs_type, oracle["fsType"].as_u64().unwrap() as u16);
    assert_eq!(meta.glyphs, oracle["glyphCount"].as_u64().unwrap() as u16);
    assert_eq!(
        meta.bmp_glyphs,
        oracle["bmpGlyphs"].as_u64().unwrap() as usize
    );
    assert_eq!(meta.font_id, oracle["fontId"].as_str().unwrap());
    assert_eq!(meta.name, oracle["name"].as_str().unwrap());
    assert_eq!(meta.asc, oracle["asc"].as_i64().unwrap() as i32);
    assert_eq!(meta.desc, oracle["desc"].as_i64().unwrap() as i32);
    assert_eq!(meta.lead, oracle["lead"].as_i64().unwrap() as i32);

    let cov_json = serde_json::to_value(face.coverage()).unwrap();
    assert_eq!(
        cov_json, oracle["coverage"],
        "coverage mismatch on {path_str}"
    );

    for (ch_str, ng) in oracle["samples"].as_object().unwrap() {
        let ch = ch_str.chars().next().unwrap();
        let outline = face.outline_for_char(ch).unwrap().unwrap();
        let ctx = format!("{path_str} '{ch}'");
        assert_eq!(outline.advance, ng["adv"].as_i64().unwrap() as i32, "{ctx}");
        assert_eq!(
            outline.contours.len(),
            ng["contours"].as_u64().unwrap() as usize,
            "{ctx}"
        );
        assert_bbox_within(outline.bbox, &ng["bbox"], 0, &ctx);
        let node_pts = ng["pts"].as_u64().unwrap() as usize;
        assert!(outline.point_count().abs_diff(node_pts) <= outline.contours.len());
        let rust_svg = contours_to_svg_path(&outline.contours);
        assert_svg_geometrically_equivalent(&rust_svg, ng["svg"].as_str().unwrap(), 0, &ctx);
    }

    let before = face.cached_outline_count();
    let preview = face
        .preview_svg(sample, FontScaleConfig::default())
        .unwrap();
    assert_eq!(face.cached_outline_count(), before);
    assert_eq!(preview.em, meta.nominal);
}

#[test]
fn parity_against_node_on_real_ttf_and_cff_otf_fonts() {
    let Some(repo) = node_repo() else {
        return;
    };
    let candidates = [
        (r"C:\Windows\Fonts\arial.ttf", "ABg8?! "),
        (r"C:\Windows\Fonts\simhei.ttf", "Ag8任务完成洛圣都 "),
        (
            r"C:\Windows\Fonts\Noto Sans SC (TrueType).otf",
            "Ag8任务完成洛圣都 ",
        ),
    ];
    for (path_str, sample) in candidates {
        let path = Path::new(path_str);
        if path.is_file() {
            verify_font_parity(&repo, path, sample);
        }
    }
}

type SvgEdge = ([i32; 2], Option<[i32; 2]>, [i32; 2]);

fn parse_svg_contours(svg: &str) -> Vec<Vec<SvgEdge>> {
    let mut contours = Vec::new();
    for raw in svg.split('Z').filter(|s| !s.is_empty()) {
        let mut bytes = raw.as_bytes();
        let (mut start, mut cur) = ([0, 0], [0, 0]);
        let mut edges = Vec::new();
        while !bytes.is_empty() {
            let cmd = bytes[0] as char;
            bytes = &bytes[1..];
            let end = bytes
                .iter()
                .position(|&b| matches!(b, b'M' | b'L' | b'Q'))
                .unwrap_or(bytes.len());
            let nums: Vec<i32> = std::str::from_utf8(&bytes[..end])
                .unwrap()
                .split_whitespace()
                .map(|s| s.parse::<i32>().unwrap())
                .collect();
            bytes = &bytes[end..];
            match cmd {
                'M' => {
                    start = [nums[0], nums[1]];
                    cur = start;
                }
                'L' => {
                    edges.push((cur, None, [nums[0], nums[1]]));
                    cur = [nums[0], nums[1]];
                }
                'Q' => {
                    edges.push((cur, Some([nums[0], nums[1]]), [nums[2], nums[3]]));
                    cur = [nums[2], nums[3]];
                }
                other => panic!("unexpected SVG command: {other}"),
            }
        }
        if cur != start {
            edges.push((cur, None, start));
        }
        contours.push(edges);
    }
    contours
}

fn assert_svg_geometrically_equivalent(rust_svg: &str, node_svg: &str, coord_tol: i32, ctx: &str) {
    let r_contours = parse_svg_contours(rust_svg);
    let n_contours = parse_svg_contours(node_svg);
    assert_eq!(r_contours.len(), n_contours.len(), "{ctx}: contour count");
    for (ci, (rc, nc)) in r_contours.iter().zip(n_contours.iter()).enumerate() {
        assert_eq!(rc.len(), nc.len(), "{ctx} contour #{ci}: edge count");
        let n = rc.len();
        let close = |p: [i32; 2], q: [i32; 2]| {
            (p[0] - q[0]).abs() <= coord_tol && (p[1] - q[1]).abs() <= coord_tol
        };
        let matched = (0..n).any(|shift| {
            (0..n).all(|i| {
                let (ra, rq, rb) = rc[i];
                let (na, nq, nb) = nc[(i + shift) % n];
                let ctrl_ok = match (rq, nq) {
                    (None, None) => true,
                    (Some(p), Some(q)) => close(p, q),
                    _ => false,
                };
                close(ra, na) && close(rb, nb) && ctrl_ok
            })
        });
        assert!(
            matched,
            "{ctx} contour #{ci}: geometry mismatch\n  rust: {rust_svg}\n  node: {node_svg}"
        );
    }
}

fn bench_3000(repo: &Path, font_path: &Path) {
    let t0 = Instant::now();
    let face = FontFace::from_file(font_path).unwrap();
    let chars: Vec<char> = face
        .bmp_codepoints()
        .filter_map(|c| char::from_u32(u32::from(c)))
        .take(3000)
        .collect();
    assert_eq!(chars.len(), 3000);
    let outlines = face
        .outlines_for_chars(chars, GlyphTransform::IDENTITY)
        .unwrap();
    let total_pts: usize = outlines
        .iter()
        .filter_map(|(_, o)| o.as_ref().map(|g| g.point_count()))
        .sum();
    let rust_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(total_pts > 10_000);

    let font_str = font_path.to_string_lossy().replace('\\', "/");
    let script = format!(
        r#"import {{ performance }} from "node:perf_hooks";
import {{ loadTtf }} from "{}";
const t0 = performance.now();
const font = loadTtf({});
let pts = 0;
for (const g of font.glyphs.slice(0, 3000)) for (const c of font.shape(g).contours) pts += c.seg.length + 1;
console.log(JSON.stringify({{ ms: performance.now() - t0, pts }}));"#,
        file_url(&repo.join("tools/ttf.mjs")),
        serde_json::to_string(&font_str).unwrap()
    );
    let out = Command::new("node")
        .args(["--input-type=module", "-e", &script])
        .output()
        .unwrap();
    assert!(out.status.success());
    let node_ms = serde_json::from_slice::<Value>(&out.stdout).unwrap()["ms"]
        .as_f64()
        .unwrap();
    let label = font_path.file_name().unwrap().to_string_lossy();
    eprintln!(
        "PERF_3000_CJK {label}: rust={rust_ms:.1}ms node={node_ms:.1}ms speedup={:.1}x pts={total_pts}",
        node_ms / rust_ms.max(0.01)
    );
}

#[test]
fn benchmark_3000_cjk_glyphs_rust_vs_node() {
    let Some(repo) = node_repo() else {
        return;
    };
    for path_str in [
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\Noto Sans SC (TrueType).otf",
    ] {
        let path = Path::new(path_str);
        if path.is_file() {
            bench_3000(&repo, path);
        }
    }
}
