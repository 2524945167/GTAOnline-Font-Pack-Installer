#![allow(clippy::unwrap_used, clippy::print_stdout)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Instant,
};

use features::font_custom::{
    Error, FontCustom, GlyphRequest, PlanRequest, RemoveRequest, catalog, import, list_imports,
    remove,
};
use rage::{
    crypto::NgKeys,
    gfx::{COMPACT_FONT, CompactBuilder, CompactFont, Contour, Movie, Segment},
};
use serde_json::{Value, json};

#[test]
fn frozen_font_custom_profiles() {
    let Some(root) = env::var_os("RUST_P5_PARITY").map(PathBuf::from) else {
        return;
    };
    let home = env::var_os("RUST_REAL_INSTALLER_HOME")
        .map_or_else(|| PathBuf::from("D:/03_Installers/安装器"), PathBuf::from);
    let backup = root.join("backup");
    fs::create_dir_all(&backup).unwrap();
    let original = backup.join("update.rpf");
    if !original.exists() {
        fs::hard_link(home.join("backup/update.rpf"), &original).unwrap();
    }
    let arial = import(&backup, Path::new("C:/Windows/Fonts/arial.ttf")).unwrap();
    import(&backup, Path::new("C:/Windows/Fonts/simhei.ttf")).unwrap();
    let otf = Path::new("C:/Windows/Fonts/Noto Sans SC (TrueType).otf");
    if otf.is_file() {
        let imported_otf = import(&backup, otf).unwrap();
        assert_eq!(imported_otf.font_type, "otf");
    }
    verify_imports(&root, &home, &backup);
    let keys = Arc::new(NgKeys::from_container(home.join("GTA5增强版字体包安装器.exe")).unwrap());
    let custom = FontCustom::new(&backup, home.join("kits"), keys);
    let profiles: Vec<_> = env::var("RUST_P5_PROFILE").map_or_else(
        |_| {
            vec![
                "subtitles".to_owned(),
                "labels".to_owned(),
                "cash".to_owned(),
                "extended".to_owned(),
            ]
        },
        |value| value.split(',').map(str::to_owned).collect(),
    );
    if let Some(profile) = profiles.first() {
        let req = request(profile, &arial.font_id);
        let start = Instant::now();
        custom.plan(&req).unwrap();
        println!(
            "{profile}: Rust first plan including baseline verification {:.3}s",
            start.elapsed().as_secs_f64()
        );
    }
    for profile in profiles {
        check_profile(&root, &home, &backup, &custom, &profile, &arial.font_id);
    }
}

fn check_profile(
    root: &Path,
    home: &Path,
    backup: &Path,
    custom: &FontCustom,
    profile: &str,
    id: &str,
) {
    let req = request(profile, id);
    let out = root.join(format!("node-{profile}"));
    fs::create_dir_all(&out).unwrap();
    let oracle = node(home, backup, &out, profile);
    let start = Instant::now();
    let bytes = custom.generate(&req).unwrap();
    let cold = start.elapsed().as_secs_f64();
    let start = Instant::now();
    let plan = serde_json::to_value(custom.plan(&req).unwrap()).unwrap();
    let warm = start.elapsed().as_secs_f64();
    println!(
        "{profile}: Node generate {:.3}s, Node plan {:.3}s, Rust generate {cold:.3}s, Rust plan {warm:.3}s",
        oracle["generateMs"].as_f64().unwrap() / 1000.0,
        oracle["planMs"].as_f64().unwrap() / 1000.0
    );
    assert_eq!(
        bytes.files.len(),
        oracle["plan"]["files"].as_array().unwrap().len()
    );
    let mut equivalent = Vec::new();
    for file in bytes.files {
        let expected = fs::read(out.join(file.path.rsplit('\\').next().unwrap())).unwrap();
        if assert_file(&file.path, &file.data, &expected) {
            equivalent.push(file.path);
        }
    }
    assert_plan(profile, &plan, &oracle["plan"], &equivalent);
    println!(
        "{profile}: {} geometry-equivalent GFX files",
        equivalent.len()
    );
    verify_preview(custom, profile, &oracle["previews"]);
}

fn verify_imports(root: &Path, home: &Path, backup: &Path) {
    let node_imports = root.join("node-imports");
    let oracle = node(home, backup, &node_imports, "import");
    let fonts = serde_json::to_value(list_imports(backup)).unwrap();
    assert_eq!(
        serde_json::to_value(catalog(backup, &home.join("kits"))).unwrap(),
        oracle["catalog"]
    );
    assert_eq!(
        fonts, oracle["fonts"],
        "Node must accept Rust import metadata"
    );
    assert_eq!(
        fonts,
        serde_json::to_value(list_imports(&node_imports)).unwrap(),
        "Rust must accept Node import metadata"
    );
    let font_id = oracle["records"][0]["fontId"].as_str().unwrap();
    let req = RemoveRequest {
        font_id: font_id.into(),
    };
    let installed = request("cash", font_id).font_custom;
    assert!(matches!(
        remove(&node_imports, &req, Some(&installed)),
        Err(Error::FontInUse)
    ));
    assert!(remove(&node_imports, &req, None).unwrap().removed);
    assert!(!remove(&node_imports, &req, None).unwrap().removed);
}

fn node(home: &Path, backup: &Path, out: &Path, profile: &str) -> Value {
    let repo = env::var_os("RUST_ORACLE_NODE_REPO").map_or_else(
        || PathBuf::from("D:/AI-Outputs/Claude/GTA5-英文字体包"),
        PathBuf::from,
    );
    let _base = fs::create_dir_all(out);
    let output = Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/font_custom_node.mjs"))
        .arg(repo.join("installer-1914/src/font-custom-1914.mjs"))
        .arg(home)
        .arg(backup)
        .arg(out)
        .arg(profile)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{profile}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn request(profile: &str, id: &str) -> PlanRequest {
    let import = json!({"source":"import","fontId":id});
    let positions = match profile {
        "subtitles" => json!({"subtitles":{"source":"classic"},"hud_help":{"source":"gta6"}}),
        "labels" => json!({"hud_area":{"source":"gta6"},"hud_district":{"source":"gta6"},
            "hud_street":{"source":"gta6"},"hud_vehicle":{"source":"vanilla"}}),
        "cash" => json!({"cash":import,"timer":{"source":"vanilla"}}),
        "extended" => json!({"general_ui":{"source":"gta6"},"player_list":import,
            "player_rank":{"source":"gta6"},"timer":{"source":"gta6"}}),
        _ => panic!("unknown profile"),
    };
    let (body, en) = if profile == "extended" {
        (105, 95)
    } else {
        (100, 100)
    };
    serde_json::from_value(
        json!({"font_custom":{"schemaVersion":1,"positions":positions},
        "bodyFontPercent":body,"enFontPercent":en,"bilingualSubtitles":profile == "subtitles"}),
    )
    .unwrap()
}

fn assert_plan(profile: &str, got: &Value, expected: &Value, equivalent: &[String]) {
    for field in ["schemaVersion", "gameBuild", "dependencies"] {
        assert_eq!(got[field], expected[field], "{profile}: {field}");
    }
    for (actual, reference) in got["files"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected["files"].as_array().unwrap())
    {
        assert_eq!(actual["path"], reference["path"]);
        if !equivalent
            .iter()
            .any(|path| Some(path.as_str()) == actual["path"].as_str())
        {
            assert_eq!(
                actual["size"], reference["size"],
                "{profile}: {}",
                actual["path"]
            );
        }
    }
    let sum = got["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["size"].as_u64().unwrap())
        .sum::<u64>();
    assert_eq!(got["bytes"], sum);
    for (actual, reference) in got["platforms"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected["platforms"].as_array().unwrap())
    {
        assert_eq!(actual, reference, "{profile}: {}", reference["lang"]);
    }
}

fn verify_preview(custom: &FontCustom, profile: &str, previews: &Value) {
    for pair in previews.as_array().unwrap() {
        let request: GlyphRequest = serde_json::from_value(pair[0].clone()).unwrap();
        let mut got = serde_json::to_value(custom.glyphs(&request).unwrap()).unwrap();
        let mut want = pair[1].clone();
        compare_svg(&got["g"], &want["g"]);
        got.as_object_mut().unwrap().remove("g");
        want.as_object_mut().unwrap().remove("g");
        assert_eq!(got, want, "{profile}: preview {}", request.lang);
    }
}

fn assert_file(name: &str, actual: &[u8], expected: &[u8]) -> bool {
    if actual == expected {
        return false;
    }
    assert!(
        name.ends_with(".gfx"),
        "{name}: first different byte {:?}",
        actual.iter().zip(expected).position(|(a, b)| a != b)
    );
    let a = Movie::parse(actual).unwrap();
    let b = Movie::parse(expected).unwrap();
    if a.encode_with(false).unwrap() == b.encode_with(false).unwrap() {
        return true;
    }
    assert_eq!(a.tags.len(), b.tags.len(), "{name}: tag count");
    for (i, (a, b)) in a.tags.iter().zip(&b.tags).enumerate() {
        if a == b {
            continue;
        }
        assert_eq!(a.code, b.code, "{name}: tag {i}");
        assert_eq!(a.long, b.long, "{name}: tag header {i}");
        assert_eq!(a.code, COMPACT_FONT, "{name}: changed tag {i} ({})", a.code);
        let left = CompactBuilder::from_font(&CompactFont::parse(&a.body).unwrap()).unwrap();
        let right = CompactBuilder::from_font(&CompactFont::parse(&b.body).unwrap()).unwrap();
        assert_eq!(
            (left.id, &left.name, left.metrics, &left.kerning),
            (right.id, &right.name, right.metrics, &right.kerning),
            "{name}: font metadata {i}"
        );
        assert_eq!(
            left.glyphs.len(),
            right.glyphs.len(),
            "{name}: glyph count {i}"
        );
        for (glyph, want) in left.glyphs.iter().zip(&right.glyphs) {
            assert_eq!(
                (glyph.0, glyph.1, glyph.2.bounds),
                (want.0, want.1, want.2.bounds)
            );
            assert_eq!(
                geometry(&glyph.2.contours),
                geometry(&want.2.contours),
                "{name}: glyph U+{:04X}, tag {i}",
                want.0,
            );
        }
    }
    true
}

type Edge = ([i32; 2], Option<[i32; 2]>, [i32; 2]);

fn geometry(contours: &[Contour]) -> Vec<Vec<Edge>> {
    let mut all: Vec<_> = contours
        .iter()
        .map(|contour| {
            let mut edges = Vec::new();
            let mut last = contour.start;
            for segment in &contour.segments {
                let (control, end) = match *segment {
                    Segment::Line(end) => (None, end),
                    Segment::Quad { control, end } => (Some(control), end),
                };
                if last != end || control.is_some() {
                    edges.push((last, control, end));
                }
                last = end;
            }
            if last != contour.start {
                edges.push((last, None, contour.start));
            }
            if let Some((index, _)) = edges.iter().enumerate().min_by_key(|(_, edge)| *edge) {
                edges.rotate_left(index);
            }
            edges
        })
        .collect();
    all.sort();
    all
}

fn compare_svg(got: &Value, want: &Value) {
    let got = got.as_object().unwrap();
    let want = want.as_object().unwrap();
    assert_eq!(got.len(), want.len());
    for (ch, glyph) in got {
        assert_eq!(glyph[0], want[ch][0], "advance {ch}");
        let a = glyph[1].as_str().unwrap();
        let b = want[ch][1].as_str().unwrap();
        if a != b {
            assert_eq!(geometry(&svg(a)), geometry(&svg(b)), "SVG {ch}");
        }
    }
}

fn svg(path: &str) -> Vec<Contour> {
    let mut contours = Vec::<Contour>::new();
    let starts = path
        .match_indices(['M', 'L', 'Q', 'Z'])
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    for pair in starts.windows(2) {
        let command = &path[pair[0]..pair[1]];
        let mut args = command[1..]
            .split_ascii_whitespace()
            .map(|s| s.parse::<i32>().unwrap());
        let mut pt = || [args.next().unwrap(), args.next().unwrap()];
        match command.as_bytes()[0] {
            b'M' => contours.push(Contour {
                start: pt(),
                segments: Vec::new(),
            }),
            b'L' => contours
                .last_mut()
                .unwrap()
                .segments
                .push(Segment::Line(pt())),
            b'Q' => contours.last_mut().unwrap().segments.push(Segment::Quad {
                control: pt(),
                end: pt(),
            }),
            _ => {}
        }
    }
    contours
}
