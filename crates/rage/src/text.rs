//! Byte-preserving text edits for game data.

mod xml;

use regex::{Captures, Regex};

pub use xml::{attributes, merge_timecycle_modifiers, pool_size, scale_value, value};

pub fn format_number(value: f64) -> String {
    if value == 0.0 {
        "0".into()
    } else if value.is_infinite() {
        if value.is_sign_negative() {
            "-Infinity".into()
        } else {
            "Infinity".into()
        }
    } else if value.is_finite() && !(1e-6..1e21).contains(&value.abs()) {
        let exponential = format!("{value:e}");
        if let Some((coefficient, exponent)) = exponential.split_once('e')
            && !exponent.starts_with('-')
        {
            return format!("{coefficient}e+{exponent}");
        }
        exponential
    } else {
        value.to_string()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("文本编辑 {target} 的命中数为 {count}，需要{expected}")]
    Count {
        target: String,
        count: usize,
        expected: &'static str,
    },
    #[error("文本模式无效：{0}")]
    Regex(#[from] regex::Error),
    #[error("文本结构无效：{0}")]
    Format(&'static str),
}

pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

pub fn encode_latin1(text: &str) -> Vec<u8> {
    text.encode_utf16().map(|unit| unit as u8).collect()
}

pub struct SkipPatterns(Vec<Regex>);

impl SkipPatterns {
    pub fn new(patterns: &[String]) -> Result<Self, Error> {
        patterns
            .iter()
            .map(|pattern| Regex::new(&format!("(?i:{pattern})")))
            .collect::<Result<_, _>>()
            .map(Self)
            .map_err(Into::into)
    }

    pub fn matches(&self, path: &str) -> bool {
        self.0.iter().any(|pattern| pattern.is_match(path))
    }
}

fn count_matches(target: String, count: usize, unique: bool) -> Result<(), Error> {
    if count == 0 || unique && count != 1 {
        return Err(Error::Count {
            target,
            count,
            expected: if unique {
                "恰好一次"
            } else {
                "至少一次"
            },
        });
    }
    Ok(())
}

fn edit(
    text: &mut String,
    regex: &Regex,
    target: String,
    unique: bool,
    mut replace: impl FnMut(&str, &Captures<'_>) -> String,
) -> Result<(), Error> {
    let mut count = 0;
    let edited = regex.replace_all(text, |caps: &Captures<'_>| {
        count += 1;
        replace(text, caps)
    });
    count_matches(target, count, unique)?;
    *text = edited.into_owned();
    Ok(())
}

pub fn literal(text: &mut String, needle: &str, replacement: &str) -> Result<(), Error> {
    if needle.is_empty() {
        count_matches(
            "textAll \"\"".into(),
            text.encode_utf16().count().saturating_sub(1),
            false,
        )?;
    }
    let re = Regex::new(&regex::escape(needle))?;
    edit(
        text,
        &re,
        format!("textAll {needle:?}"),
        false,
        |text, caps| substitution(text, caps, replacement),
    )
}

pub fn hud_color(text: &mut String, name: &str, rgba: &[u8]) -> Result<(), Error> {
    let re = Regex::new(&format!(r"(?m)^({})([ \t]+)[^\r\n]*", regex::escape(name)))?;
    let color = rgba
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join("\t");
    edit(text, &re, format!("hudColors {name}"), false, |_, caps| {
        format!("{}{}RGBA\t{color}", &caps[1], &caps[2])
    })
}

fn substitution(text: &str, caps: &Captures<'_>, template: &str) -> String {
    let Some(hit) = caps.get(0) else {
        return template.into();
    };
    let mut result = String::new();
    let mut rest = template;
    while let Some((prefix, tail)) = rest.split_once('$') {
        result.push_str(prefix);
        if let Some(after) = tail.strip_prefix('$') {
            result.push('$');
            rest = after;
        } else if let Some(after) = tail.strip_prefix('&') {
            result.push_str(hit.as_str());
            rest = after;
        } else if tail.as_bytes().first() == Some(&96) {
            result.push_str(&text[..hit.start()]);
            rest = &tail[1..];
        } else if let Some(after) = tail.strip_prefix('\'') {
            result.push_str(&text[hit.end()..]);
            rest = after;
        } else if let Some((index, length)) = group_index(tail, caps.len()) {
            if let Some(group) = caps.get(index) {
                result.push_str(group.as_str());
            }
            rest = &tail[length..];
        } else {
            result.push('$');
            rest = tail;
        }
    }
    result.push_str(rest);
    result
}

fn group_index(tail: &str, groups: usize) -> Option<(usize, usize)> {
    (1..=2).rev().find_map(|length| {
        let digits = tail.get(..length)?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let index = digits.parse::<usize>().ok()?;
        (index > 0 && index < groups).then_some((index, length))
    })
}
