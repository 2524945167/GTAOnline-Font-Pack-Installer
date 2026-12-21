use std::collections::BTreeSet;

use regex::{Captures, Regex};

use super::{Error, count_matches, edit, encode_latin1, latin1, substitution};

fn value_pattern(tag: &str) -> Result<Regex, Error> {
    Ok(Regex::new(&format!(
        r#"(<{} value=")([^"]*)(")"#,
        regex::escape(tag)
    ))?)
}

pub fn value(text: &mut String, tag: &str, value: &str, unique: bool) -> Result<(), Error> {
    // Node counts the prefix and closing quote as its only capture groups.
    let pattern = Regex::new(&format!(r#"(<{} value=")[^"]*(")"#, regex::escape(tag)))?;
    let template = format!("$1{value}$2");
    edit(
        text,
        &pattern,
        format!("<{tag} value>"),
        unique,
        |text, caps| substitution(text, caps, &template),
    )
}

pub fn scale_value(text: &mut String, tag: &str, factor: f64) -> Result<(), Error> {
    let pattern = value_pattern(tag)?;
    edit(
        text,
        &pattern,
        format!("xmlScale <{tag} value>"),
        false,
        |_, caps| {
            let value = number(&caps[2]) * factor;
            let value = if tag == "endRadius" {
                value
            } else {
                let floor = value.floor();
                if value - floor >= 0.5 {
                    floor + 1.0
                } else {
                    floor
                }
            };
            let value = super::format_number(value);
            format!("{}{value}{}", &caps[1], &caps[3])
        },
    )
}

fn number(text: &str) -> f64 {
    let text = text.trim();
    if text.is_empty() {
        return 0.0;
    }
    for (prefixes, radix) in [(["0x", "0X"], 16), (["0o", "0O"], 8), (["0b", "0B"], 2)] {
        if let Some(value) = prefixes.iter().find_map(|prefix| text.strip_prefix(prefix)) {
            return u64::from_str_radix(value, radix).map_or(f64::NAN, |value| value as f64);
        }
    }
    text.parse().unwrap_or(f64::NAN)
}

pub fn attributes<'a>(
    text: &mut String,
    tag: &str,
    condition: Option<(&str, &[String])>,
    values: impl IntoIterator<Item = (&'a str, String)>,
) -> Result<(), Error> {
    let tag_pattern = Regex::new(&format!(r"(?-u:<{}\b)([^>]*)>", regex::escape(tag)))?;
    let filter = condition
        .map(|(name, allowed)| {
            Ok::<_, Error>((
                Regex::new(&format!(
                    r#"(?-u:\b){}\s*=\s*"([^"]*)""#,
                    regex::escape(name)
                ))?,
                allowed,
            ))
        })
        .transpose()?;
    let patterns = values
        .into_iter()
        .map(|(name, value)| {
            let pattern = Regex::new(&format!(
                r#"((?-u:\b){}\s*=\s*")[^"]*(")"#,
                regex::escape(name)
            ))?;
            Ok::<_, Error>((name, value, pattern))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut count = 0;
    let output = tag_pattern.replace_all(text, |caps: &Captures<'_>| {
        let original = &caps[1];
        if filter.as_ref().is_some_and(|(regex, allowed)| {
            !regex
                .captures(original)
                .and_then(|cap| cap.get(1))
                .is_some_and(|found| allowed.iter().any(|value| value == found.as_str()))
        }) {
            return caps[0].to_owned();
        }
        count += 1;
        let mut attrs = original.to_owned();
        for (name, value, pattern) in &patterns {
            if let Some(capture) = pattern.captures(&attrs) {
                let replacement = substitution(&attrs, &capture, &format!("$1{value}$2"));
                if let Some(found) = capture.get(0) {
                    attrs.replace_range(found.range(), &replacement);
                }
            } else {
                attrs = format!("\n\t\t{name} = \"{value}\"{attrs}");
            }
        }
        format!("<{tag}{attrs}>")
    });
    count_matches(format!("xmlAttr <{tag}>"), count, false)?;
    *text = output.into_owned();
    Ok(())
}

pub fn pool_size(text: &mut String, pool: &str, size: u64) -> Result<(), Error> {
    let re = Regex::new(&format!(
        r#"(<PoolName>{}</PoolName>\s*<PoolSize value=")[0-9]+(")"#,
        regex::escape(pool)
    ))?;
    edit(text, &re, format!("poolSizes {pool}"), true, |_, caps| {
        format!("{}{size}{}", &caps[1], &caps[2])
    })
}

pub fn merge_timecycle_modifiers(modified: &[u8], original: &[u8]) -> Result<Vec<u8>, Error> {
    let mut result = latin1(modified);
    let vanilla = latin1(original);
    let names = Regex::new(r#"<modifier name="([^"]+)""#)?;
    let known: BTreeSet<_> = names
        .captures_iter(&result)
        .map(|caps| caps[1].to_lowercase())
        .collect();
    let blocks = Regex::new(r#"<modifier name="([^"]+)"[^>]*?(?:/>|>[\s\S]*?</modifier>)"#)?;
    let end = result
        .rfind("</timecycle_modifier_data>")
        .ok_or(Error::Format("缺少 </timecycle_modifier_data>"))?;
    let mut missing = String::new();
    for block in blocks.captures_iter(&vanilla) {
        if !known.contains(&block[1].to_lowercase()) {
            missing.push_str(&block[0]);
            missing.push('\n');
        }
    }
    result.insert_str(end, &missing);
    Ok(encode_latin1(&result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_attributes_and_preserves_markup() {
        let mut input = r#"<T id="a" value="2"/> <T id="b"/>"#.to_owned();
        attributes(
            &mut input,
            "T",
            Some(("id", &["a".into()])),
            [("value", "8".into())],
        )
        .expect("edit");
        assert_eq!(input, r#"<T id="a" value="8"/> <T id="b"/>"#);
        assert!(
            value(
                &mut "<T value=\"2\"/><T value=\"3\"/>".into(),
                "T",
                "4",
                true
            )
            .is_err()
        );
        assert_eq!(encode_latin1(&latin1(&[0, 128, 255])), [0, 128, 255]);
    }
}
