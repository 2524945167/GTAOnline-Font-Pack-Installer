use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::{Captures, Regex};

use super::common::mod_paths_ordered;

pub struct TcModStrip;

impl Op for TcModStrip {
    const NAME: &'static str = "tcModStrip";
    const SUMMARY: &'static str = "从所有时间循环修饰器里删掉指定的数值行";
    const EXAMPLE: &'static str = r#"["lens_dist_coeff"]"#;
    const PHASE: Phase = Phase::TcModStrip;
    type Config = Vec<String>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cfg.is_empty() {
            return Ok(());
        }
        let tags: Vec<String> = cfg.iter().map(|t| regex::escape(t)).collect();
        let row_re = Regex::new(&format!(
            r"(?m)^[ \t]*<(?:{})>[^<]*</[a-z0-9_]+>[ \t]*\r?\n",
            tags.join("|")
        ))
        .map_err(|err| Error::Invalid(format!("tcModStrip 正则无效：{err}")))?;
        let mod_re = Regex::new(
            r#"(?s)(<modifier name="[^"]+"[^>]*?numMods=")(\d+)("[^>]*>)(.*?</modifier>)"#,
        )
        .map_err(|err| Error::Invalid(format!("tcModStrip 正则无效：{err}")))?;

        for path in mod_paths_ordered(cx)? {
            let before = text::latin1(&cx.read(&path)?);
            let after = mod_re
                .replace_all(&before, |caps: &Captures<'_>| {
                    let mut removed = 0u64;
                    let body = row_re.replace_all(&caps[4], |_: &Captures<'_>| {
                        removed += 1;
                        ""
                    });
                    if removed == 0 {
                        return caps[0].to_owned();
                    }
                    let prev = caps[2].parse::<u64>().unwrap_or(0);
                    let next = prev.saturating_sub(removed);
                    format!("{}{next}{}{body}", &caps[1], &caps[3])
                })
                .into_owned();
            if after != before {
                cx.edit(&path, text::encode_latin1(&after))?;
            }
        }
        Ok(())
    }
}
