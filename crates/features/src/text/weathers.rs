use std::ops::Range;

use engine::ops::{Ctx, Error, Op, Phase, Result};
use regex::{Captures, Regex};

use crate::support::edit_text;

const WEATHER_PATH: &str = "update.rpf/common/data/levels/gta5/weather.xml";
/// Snow has no turn in the game's rotation. When such a weather is wanted, every eighth turn is
/// given away.
const SPARE_TURN: usize = 8;

pub struct Weathers;

impl Op for Weathers {
    const NAME: &'static str = "weathers";
    const SUMMARY: &'static str = "只让指定的天气出现";
    const EXAMPLE: &'static str = r#"["EXTRASUNNY","CLEAR","CLOUDS"]"#;
    const PHASE: Phase = Phase::Weathers;
    type Config = Vec<String>;

    fn apply(wanted: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        edit_text(cx, WEATHER_PATH, |xml| {
            replace_looks(xml, wanted)?;
            replace_turns(xml, wanted)
        })
    }
}

/// Scripts pick weathers outside the rotation, so the unwanted ones get the looks of the first.
fn replace_looks(xml: &mut String, wanted: &[String]) -> Result<()> {
    let item = regex(r"(?s)<Item>\s*<Name>(\w+)</Name>.*?</Item>")?;
    let range = section(xml, "WeatherTypes")?;
    let types = xml[range.clone()].to_owned();
    let find = |name: &str| item.captures_iter(&types).find(|caps| &caps[1] == name);
    if let Some(unknown) = wanted.iter().find(|name| find(name).is_none()) {
        return Err(Error::Invalid(format!(
            "weathers：weather.xml 中找不到天气 {unknown}"
        )));
    }
    let first = wanted
        .first()
        .ok_or_else(|| Error::Invalid("weathers：至少要有一种天气".into()))?;
    let looks = find(first).map_or(String::new(), |caps| caps[0].to_owned());
    let updated = item.replace_all(&types, |caps: &Captures<'_>| {
        if wanted.iter().any(|name| *name == caps[1]) {
            return caps[0].to_owned();
        }
        // The game lays snow and makes roads slippery for the name XMAS, whatever the entry holds.
        let name = if &caps[1] == "XMAS" {
            "XMAS_OFF"
        } else {
            &caps[1]
        };
        looks.replacen(
            &format!("<Name>{first}</Name>"),
            &format!("<Name>{name}</Name>"),
            1,
        )
    });
    xml.replace_range(range, &updated);
    Ok(())
}

/// Wanted weathers keep their turns and share those of the others; every turn keeps its length.
fn replace_turns(xml: &mut String, wanted: &[String]) -> Result<()> {
    let turn = regex(r"<CycleName>(\w+)</CycleName>")?;
    let range = section(xml, "WeatherCycles")?;
    let turns = xml[range.clone()].to_owned();
    let has_turn = |name: &String| turn.captures_iter(&turns).any(|caps| caps[1] == **name);
    let spare = !wanted.iter().all(has_turn);
    let mut shared = wanted.iter().cycle();
    let mut at = 0;
    let updated = turn.replace_all(&turns, |caps: &Captures<'_>| {
        at += 1;
        let kept = wanted.iter().find(|name| **name == caps[1]);
        let kept = kept.filter(|_| !(spare && at % SPARE_TURN == 0));
        let name = kept.or_else(|| shared.next()).map_or("", String::as_str);
        format!("<CycleName>{name}</CycleName>")
    });
    xml.replace_range(range, &updated);
    Ok(())
}

fn regex(pattern: &str) -> Result<Regex> {
    Regex::new(pattern).map_err(|err| Error::Invalid(format!("weathers 正则无效：{err}")))
}

fn section(xml: &str, tag: &str) -> Result<Range<usize>> {
    let open = format!("<{tag}>");
    let inside = xml.find(&open).and_then(|at| {
        let start = at + open.len();
        let length = xml[start..].find(&format!("</{tag}>"))?;
        Some(start..start + length)
    });
    inside.ok_or_else(|| Error::Invalid(format!("weather.xml 缺少 {tag}")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{replace_looks, replace_turns};

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn unwanted_weathers_look_like_the_first() {
        let table = |rows: [(&str, &str); 4]| {
            let rows = rows.map(|(name, looks)| {
                format!("<Item>\r\n<Name>{name}</Name>\r\n<Rain value=\"{looks}\"/></Item>")
            });
            format!("<WeatherTypes>{}</WeatherTypes>", rows.concat())
        };
        let stock = table([("CLEAR", "0"), ("FOGGY", "1"), ("RAIN", "2"), ("XMAS", "3")]);
        let mut xml = stock.clone();
        replace_looks(&mut xml, &names(&["RAIN", "FOGGY"])).unwrap();
        let expected = table([
            ("CLEAR", "2"),
            ("FOGGY", "1"),
            ("RAIN", "2"),
            ("XMAS_OFF", "2"),
        ]);
        assert_eq!(xml, expected);
        assert!(replace_looks(&mut stock.clone(), &names(&["HAIL"])).is_err());
        assert!(replace_looks(&mut stock.clone(), &[]).is_err());
    }

    #[test]
    fn unwanted_turns_go_to_the_wanted_weathers() {
        let table = |turns: &[&str]| {
            let rows: String = turns
                .iter()
                .enumerate()
                .map(|(at, name)| {
                    format!("<CycleName>{name}</CycleName><TimeMult value=\"{at}\"/>")
                })
                .collect();
            format!("<WeatherCycles>{rows}</WeatherCycles>")
        };
        let turns = |stock: &[&str], wanted: &[&str]| {
            let mut xml = table(stock);
            replace_turns(&mut xml, &names(wanted)).unwrap();
            xml
        };
        let stock = ["CLEAR", "RAIN", "FOGGY", "RAIN"];
        let expected = table(&["CLEAR", "CLEAR", "FOGGY", "FOGGY"]);
        assert_eq!(turns(&stock, &["CLEAR", "FOGGY"]), expected);
        assert_eq!(turns(&stock, &stock[..3]), table(&stock));
        let snowy = turns(&["CLEAR"; 16], &["SNOW", "CLEAR"]);
        assert_eq!(snowy.matches("SNOW").count(), 1);
    }
}
