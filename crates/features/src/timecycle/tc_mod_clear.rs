use std::collections::BTreeSet;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::{Captures, Regex};

use super::common::mod_paths_ordered;

pub struct TcModClear;

impl Op for TcModClear {
    const NAME: &'static str = "tcModClear";
    const SUMMARY: &'static str = "清空指定名称的时间循环修饰器，让它不再起作用";
    const EXAMPLE: &'static str = r#"["Sniper","telescope"]"#;
    const PHASE: Phase = Phase::TcModClear;
    type Config = Vec<String>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if cfg.is_empty() {
            return Ok(());
        }
        let want: BTreeSet<&str> = cfg.iter().map(String::as_str).collect();
        let mod_re =
            Regex::new(r#"(?s)(<modifier\s+name="([^"]+)"[^>]*?)(?:\s*/>|>.*?</modifier>)"#)
                .map_err(|err| Error::Invalid(format!("tcModClear 正则无效：{err}")))?;
        let count_re = Regex::new(r#"numMods="\d+""#)
            .map_err(|err| Error::Invalid(format!("tcModClear 正则无效：{err}")))?;
        let mut seen = BTreeSet::<String>::new();

        for path in mod_paths_ordered(cx)? {
            let before = text::latin1(&cx.read(&path)?);
            let after = mod_re
                .replace_all(&before, |caps: &Captures<'_>| {
                    let name = &caps[2];
                    if !want.contains(name) {
                        return caps[0].to_owned();
                    }
                    seen.insert(name.to_owned());
                    let open = count_re.replace(&caps[1], r#"numMods="0""#);
                    format!("{open}>\r\n  </modifier>")
                })
                .into_owned();
            if after != before {
                cx.edit(&path, text::encode_latin1(&after))?;
            }
        }

        let missing: Vec<&str> = want
            .iter()
            .copied()
            .filter(|k| !seen.contains(*k))
            .collect();
        if !missing.is_empty() {
            return Err(Error::Invalid(format!(
                "tcModClear：找不到 modifier：{}",
                missing.join(", ")
            )));
        }
        Ok(())
    }
}
