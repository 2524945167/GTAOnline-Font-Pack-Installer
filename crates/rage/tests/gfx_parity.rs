#![allow(clippy::print_stdout, clippy::unwrap_used)]

use std::{env, path::PathBuf, sync::Arc};

use rage::{
    crypto::NgKeys,
    gfx::{COMPACT_FONT, CompactBuilder, CompactFont, Movie},
    rpf::Archive,
};

#[test]
fn vanilla_movies_and_compact_glyphs() {
    let (Some(update), Some(game), Some(container)) = (
        env::var_os("RUST_P4_UPDATE"),
        env::var_os("RUST_GAME"),
        env::var_os("RUST_ORACLE_CONTAINER"),
    ) else {
        return;
    };
    let keys = Arc::new(NgKeys::from_container(PathBuf::from(container)).unwrap());
    let update =
        Archive::open_named(PathBuf::from(update), "update.rpf", Arc::clone(&keys)).unwrap();
    let mut font_files = ["efigs", "chinesesimp", "chinese", "japanese", "korean"]
        .map(|lang| format!("font_lib_{lang}_pc.gfx"))
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let mut update_movies = 0;
    let mut game_movies = 0;
    let mut layouts = 0;
    for archive in std::iter::once(update).chain(
        ["x64a.rpf", "x64b.rpf"]
            .into_iter()
            .map(|name| Archive::open(PathBuf::from(&game).join(name), Arc::clone(&keys)).unwrap()),
    ) {
        let is_update = archive.root().name() == "update.rpf";
        for entry in archive.entries() {
            let name = entry.entry().name();
            let font = font_files.contains(name);
            if !font
                && !(name.ends_with(".gfx")
                    && (name.contains("landing")
                        || name.contains("subtitle")
                        || matches!(name, "hud.gfx" | "mp_mm_card_freemode.gfx")
                        || !is_update && game_movies < 8))
            {
                continue;
            }
            let bytes = entry.read().unwrap();
            let movie = Movie::parse(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(movie.encode().unwrap(), bytes, "{name}");
            if is_update {
                update_movies += 1;
            } else {
                game_movies += 1;
            }
            if font {
                let count = verify_compact_fonts(&movie, name);
                if count > 0 {
                    font_files.remove(name);
                }
                layouts += count;
                println!("{name}: {count} glyphs");
            }
        }
    }
    println!("update: {update_movies} movies, x64: {game_movies} movies, {layouts} glyphs");
    assert!(update_movies >= 2 && game_movies > 0);
    assert!(font_files.is_empty(), "missing fonts: {font_files:?}");
}

fn verify_compact_fonts(movie: &Movie, name: &str) -> usize {
    let mut count = 0;
    for tag in movie.tags.iter().filter(|tag| tag.code == COMPACT_FONT) {
        let font = CompactFont::parse(&tag.body).unwrap_or_else(|error| panic!("{name}: {error}"));
        let original =
            CompactBuilder::from_font(&font).unwrap_or_else(|error| panic!("{name}: {error}"));
        let encoded = original
            .encode()
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let decoded = CompactFont::parse(&encoded).unwrap();
        let rewritten = CompactBuilder::from_font(&decoded).unwrap();
        assert_eq!(font.encode(), tag.body, "{name}");
        assert_eq!(original.metrics, rewritten.metrics, "{name}");
        assert_eq!(original.kerning, rewritten.kerning, "{name}");
        assert_eq!(original.glyphs.len(), rewritten.glyphs.len(), "{name}");
        for (a, b) in original.glyphs.iter().zip(&rewritten.glyphs) {
            assert_eq!(a, b, "{name}, code U+{:04X}", a.0);
        }
        count += original.glyphs.len();
    }
    count
}
