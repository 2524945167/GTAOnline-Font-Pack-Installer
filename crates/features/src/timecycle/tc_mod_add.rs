use std::collections::BTreeSet;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::{Captures, Regex};

use super::common::{mod_paths_ordered, modifier_block_regex, replace_simple_tag};
use crate::support::{Map, Scalar, Targets};

pub struct TcModAdd;

impl Op for TcModAdd {
    const NAME: &'static str = "tcModAdd";
    const SUMMARY: &'static str = "向时间循环修饰器添加或更新字段";
    const EXAMPLE: &'static str = r#"{"WATER_port":{"fog_start":"100000.000 100000.000"}}"#;
    const KEYS: &'static [&'static str] = &["修饰器名", "字段名"];
    const PHASE: Phase = Phase::TcModAdd;
    type Config = Targets<Scalar>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let mod_re = modifier_block_regex()?;
        let close_re = Regex::new(r"(\s*)</modifier>$")
            .map_err(|err| Error::Invalid(format!("tcModAdd 正则无效：{err}")))?;
        let count_re = Regex::new(r#"numMods="(\d+)""#)
            .map_err(|err| Error::Invalid(format!("tcModAdd 正则无效：{err}")))?;
        let mut seen = BTreeSet::<String>::new();

        for path in mod_paths_ordered(cx)? {
            let before = text::latin1(&cx.read(&path)?);
            let after = mod_re
                .replace_all(&before, |caps: &Captures<'_>| {
                    let block = &caps[0];
                    let mname = &caps[1];
                    let Some(fields) = cfg.get(mname) else {
                        return block.to_owned();
                    };
                    if block.ends_with("/>") {
                        return block.to_owned();
                    }
                    seen.insert(mname.to_owned());
                    apply_add_to_block(block, fields, &close_re, &count_re)
                })
                .into_owned();
            if after != before {
                cx.edit(&path, text::encode_latin1(&after))?;
            }
        }

        let missing: Vec<&str> = cfg
            .keys()
            .filter(|k| !seen.contains(k.as_str()))
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            return Err(Error::Invalid(format!(
                "tcModAdd：找不到 modifier：{}",
                missing.join(", ")
            )));
        }
        Ok(())
    }
}

fn apply_add_to_block(
    block: &str,
    fields: &Map<Scalar>,
    close_re: &Regex,
    count_re: &Regex,
) -> String {
    let mut out = block.to_owned();
    let mut added = 0u64;
    for (tag, val) in fields {
        let val_str = val.to_string();
        if !replace_simple_tag(&mut out, tag, &val_str) {
            out = close_re
                .replace(&out, |c: &Captures<'_>| {
                    format!("\n    <{tag}>{val_str}</{tag}>{}</modifier>", &c[1])
                })
                .into_owned();
            added += 1;
        }
    }
    if added > 0 {
        out = count_re
            .replace(&out, |c: &Captures<'_>| {
                let prev = c[1].parse::<u64>().unwrap_or(0);
                format!(r#"numMods="{}""#, prev + added)
            })
            .into_owned();
    }
    out
}
