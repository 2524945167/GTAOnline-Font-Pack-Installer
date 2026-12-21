use std::collections::BTreeSet;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::{Captures, Regex};

use super::common::{mod_paths_ordered, replace_simple_tag};
use crate::support::{Scalar, Targets};

pub struct TcModSet;

impl Op for TcModSet {
    const NAME: &'static str = "tcModSet";
    const SUMMARY: &'static str = "设置时间循环修饰器中的现有字段";
    const EXAMPLE: &'static str = r#"{"MP_Casino_Tunnel":{"fog_density":"0.000 0.000"}}"#;
    const KEYS: &'static [&'static str] = &["修饰器名", "字段名"];
    const PHASE: Phase = Phase::TcModSet;
    type Config = Targets<Scalar>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let mod_re = Regex::new(r#"(?s)(<modifier name="([^"]+)"[^>]*>)(.*?)(</modifier>)"#)
            .map_err(|err| Error::Invalid(format!("tcModSet 正则无效：{err}")))?;
        let mut seen = BTreeSet::<String>::new();

        for path in mod_paths_ordered(cx)? {
            let before = text::latin1(&cx.read(&path)?);
            let mut err: Option<Error> = None;
            let after = mod_re
                .replace_all(&before, |caps: &Captures<'_>| {
                    if err.is_some() {
                        return caps[0].to_owned();
                    }
                    let mname = &caps[2];
                    let Some(fields) = cfg.get(mname) else {
                        return caps[0].to_owned();
                    };
                    seen.insert(mname.to_owned());
                    let mut body = caps[3].to_owned();
                    for (tag, val) in fields {
                        if !replace_simple_tag(&mut body, tag, &val.to_string()) {
                            err = Some(Error::Invalid(format!(
                                "tcModSet：{mname} 中找不到 <{tag}>"
                            )));
                            return caps[0].to_owned();
                        }
                    }
                    format!("{}{body}{}", &caps[1], &caps[4])
                })
                .into_owned();
            if let Some(error) = err {
                return Err(error);
            }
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
                "tcModSet：找不到 modifier：{}",
                missing.join(", ")
            )));
        }
        Ok(())
    }
}
