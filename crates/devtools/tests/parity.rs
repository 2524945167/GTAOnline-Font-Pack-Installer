#![allow(clippy::unwrap_used)]

use std::{env, fs, path::PathBuf};

use devtools::{font, keys::KeySource, rpf};
use rage::gfx::{Contour, Font3, Font3Glyph, Font3Layout, Movie, Outline, Segment};

#[test]
fn reads_node_and_rust_signatures() {
    let Some(root) = env::var_os("RUST_P9A_FIXTURES").map(PathBuf::from) else {
        return;
    };
    let public = fs::read_to_string(root.join("public.b64")).unwrap();
    for folder in ["rel-node", "rel-rust"] {
        let path = root.join(folder);
        let body = fs::read(path.join("update.json")).unwrap();
        let signature = fs::read_to_string(path.join("update.sig")).unwrap();
        update::verify_manifest_signature(&body, &signature, &public).unwrap();
        update::parse_and_validate_manifest(&body, false).unwrap();
    }
}

#[test]
fn converts_nested_plain_tocs_without_touching_input() {
    let Some(root) = env::var_os("RUST_P9A_FIXTURES").map(PathBuf::from) else {
        return;
    };
    let keys = KeySource::default();
    let input = root.join("open/sample.rpf");
    let before = fs::read(&input).unwrap();
    let temp = tempfile::tempdir_in(&root).unwrap();
    let output = temp.path().join("sample.rpf");
    assert_eq!(rpf::ngfix(&keys, &input, &output).unwrap().len(), 2);
    assert_eq!(fs::read(input).unwrap(), before);
    assert_eq!(
        fs::read(output).unwrap(),
        fs::read(root.join("ng-node/sample.rpf")).unwrap()
    );
}

#[test]
fn renders_define_font_3_with_missing_glyph_marker() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("font.gfx");
    let output = temp.path().join("font.png");
    let header = b"GFX\x09\x0f\0\0\0\0\0\0\0\0\0\0";
    let mut movie = Movie::parse(header).unwrap();
    let glyph = Font3Glyph {
        code: u16::from(b'A'),
        advance: 4800,
        outline: Outline::from_contours(vec![Contour {
            start: [0, 0],
            segments: vec![
                Segment::Line([0, -3000]),
                Segment::Line([3200, -3000]),
                Segment::Line([3200, 0]),
            ],
        }]),
    };
    let tag = Font3 {
        id: 1,
        name: b"A".to_vec(),
        flags: 0,
        language: 0,
        layout: Some(Font3Layout {
            ascent: 3000,
            descent: 0,
            leading: 0,
            kerning: vec![],
        }),
        glyphs: vec![glyph],
    }
    .encode()
    .unwrap();
    movie.tags.insert(0, tag);
    fs::write(&input, movie.encode().unwrap()).unwrap();
    font::render(
        &KeySource::default(),
        input.to_str().unwrap(),
        "A",
        "A字",
        &output,
        0.26,
    )
    .unwrap();
    let image = image::open(output).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (1700, 164));
    assert!(image.pixels().any(|p| p.0 == [17, 17, 17, 255]));
    assert!(image.pixels().any(|p| p.0 == [255, 221, 221, 255]));
    assert!(image.pixels().any(|p| p.0 == [255, 153, 0, 255]));
}
