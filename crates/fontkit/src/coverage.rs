use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The five game font platforms in canonical order matching `platforms` in `font-custom-1914.mjs`.
pub const PLATFORMS: &[&str] = &["efigs", "chinesesimp", "chinese", "japanese", "korean"];

/// Sample phrases paired 1:1 with `PLATFORMS` (`textSample` + `' '` + `digits`).
pub const PLATFORM_SAMPLES: &[(&str, &str)] = &[
    ("efigs", "Mission complete 0123456789"),
    ("chinesesimp", "任务完成，洛圣都 0123456789"),
    ("chinese", "任務完成，洛聖都 0123456789"),
    ("japanese", "ミッション完了 0123456789"),
    ("korean", "임무 완료 0123456789"),
];

/// Coverage result for one game font platform (`{lang, sample, missing}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageRow {
    pub lang: String,
    pub sample: String,
    pub missing: Vec<String>,
}

/// Characters permitted to have an empty outline (`blankAllowed` in `font-custom-1914.mjs`).
pub fn is_blank_allowed(ch: char) -> bool {
    let code = u32::from(ch);
    ch.is_whitespace()
        || code < 32
        || (0x007F..=0x009F).contains(&code)
        || (0xE000..=0xF8FF).contains(&code)
        || (0x200B..=0x200F).contains(&code)
        || code == 0x00AD
        || code == 0xFEFF
}

/// Evaluates missing characters from `required` in first-seen deduplicated order.
pub fn missing_required_chars(
    required: impl IntoIterator<Item = char>,
    mut has_char: impl FnMut(char) -> bool,
) -> Vec<char> {
    let mut seen = BTreeSet::new();
    let mut missing = Vec::new();
    for ch in required {
        if seen.insert(ch) && !has_char(ch) {
            missing.push(ch);
        }
    }
    missing
}

/// Computes the five-platform coverage table (`fontCoverage` in `font-custom-1914.mjs`).
pub fn compute_platform_coverage(mut has_char: impl FnMut(char) -> bool) -> Vec<CoverageRow> {
    PLATFORM_SAMPLES
        .iter()
        .map(|&(lang, sample)| {
            let missing = missing_required_chars(sample.chars(), &mut has_char)
                .into_iter()
                .map(|c| c.to_string())
                .collect();
            CoverageRow {
                lang: lang.to_string(),
                sample: sample.to_string(),
                missing,
            }
        })
        .collect()
}
