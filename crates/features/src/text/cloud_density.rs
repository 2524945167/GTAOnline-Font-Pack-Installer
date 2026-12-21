use std::collections::{BTreeMap, BTreeSet};

use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::text;
use regex::{Captures, Regex};

use crate::support::{Map, Targets};

const CLOUD_PATH: &str = "update.rpf/common/data/cloudkeyframes.xml";
const WEATHER_PATH: &str = "update.rpf/common/data/levels/gta5/weather.xml";

pub struct CloudDensity;

impl Op for CloudDensity {
    const NAME: &'static str = "cloudDensity";
    const SUMMARY: &'static str = "调整天气中的云层密度";
    const EXAMPLE: &'static str = r#"{"*":{"0":0,"4":0}}"#;
    const KEYS: &'static [&'static str] = &[
        "云层配置名，* 表示全部，@天气名 表示只改该天气",
        "时间点（小时）",
    ];
    const PHASE: Phase = Phase::CloudDensity;
    type Config = Targets<f64>;

    fn apply(cfg: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let mut cloud = text::latin1(&cx.read(CLOUD_PATH)?);
        let orig_weather = text::latin1(&cx.read(WEATHER_PATH)?);
        let mut weather = orig_weather.clone();
        let resolved = resolve_targets(cfg, &mut cloud, &mut weather)?;
        apply_density_edits(&mut cloud, &resolved)?;

        cx.edit(CLOUD_PATH, text::encode_latin1(&cloud))?;
        if weather != orig_weather {
            cx.edit(WEATHER_PATH, text::encode_latin1(&weather))?;
        }
        Ok(())
    }
}

fn resolve_targets(
    cfg: &Targets<f64>,
    cloud: &mut String,
    weather: &mut String,
) -> Result<BTreeMap<String, BTreeMap<String, f64>>> {
    let mut resolved: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for (key, times) in cfg {
        let target_name = if let Some(w) = key.strip_prefix('@') {
            split_shared_weather_setting(w, cloud, weather)?
        } else {
            key.clone()
        };
        let slot = resolved.entry(target_name).or_default();
        for (time_key, &density) in times {
            let norm_key = canonical_time_key(time_key)?;
            slot.insert(norm_key, density);
        }
    }
    Ok(resolved)
}

fn split_shared_weather_setting(
    w: &str,
    cloud: &mut String,
    weather: &mut String,
) -> Result<String> {
    let pat = Regex::new(&format!(
        r"(?s)(<Name>{}</Name>.*?<CloudSettingsName>)([^<]+)(<)",
        regex::escape(w)
    ))
    .map_err(|err| Error::Invalid(format!("cloudDensity 正则无效：{err}")))?;
    let Some(caps) = pat.captures(weather) else {
        return Err(Error::Invalid(format!(
            "cloudDensity：weather.xml 中找不到天气 {w}"
        )));
    };
    let shared_name = caps[2].to_owned();
    let count_re = Regex::new(r"<CloudSettingsName>([^<]+)<")
        .map_err(|err| Error::Invalid(format!("cloudDensity 正则无效：{err}")))?;
    let refs = count_re
        .captures_iter(weather)
        .filter(|c| c[1] == shared_name)
        .count();
    if refs <= 1 {
        return Ok(shared_name);
    }
    let split_name = format!("{shared_name}_{w}");
    let item_re = Regex::new(&format!(
        r"(?s)<Item>\s*<Name>{}</Name>.*?</Item>",
        regex::escape(&shared_name)
    ))
    .map_err(|err| Error::Invalid(format!("cloudDensity 正则无效：{err}")))?;
    let Some(found) = item_re.find(cloud) else {
        return Err(Error::Invalid(format!(
            "cloudDensity：cloudkeyframes.xml 中找不到配置 {shared_name}"
        )));
    };
    let block = found.as_str().to_owned();
    let cloned = block.replacen(
        &format!("<Name>{shared_name}</Name>"),
        &format!("<Name>{split_name}</Name>"),
        1,
    );
    let replacement = format!("{block}\n    {cloned}");
    cloud.replace_range(found.range(), &replacement);

    let updated_weather = pat
        .replace(weather.as_str(), format!("${{1}}{split_name}${{3}}"))
        .into_owned();
    *weather = updated_weather;
    Ok(split_name)
}

fn apply_density_edits(
    cloud: &mut String,
    resolved: &BTreeMap<String, BTreeMap<String, f64>>,
) -> Result<()> {
    let section_re = Regex::new(
        r"(?s)(<Name>(\w+)</Name>.*?<CloudDensityShift_Scale_ScatteringConst_Scale>.*?<keyEntryData[^>]*>)(.*?)(</keyEntryData>)",
    )
    .map_err(|err| Error::Invalid(format!("cloudDensity 正则无效：{err}")))?;
    let row_re = Regex::new(r"(?m)^([ \t]*)([\d.]+)(\s+)([-\d.]+)(\s+)([-\d.]+)")
        .map_err(|err| Error::Invalid(format!("cloudDensity 正则无效：{err}")))?;

    let wildcard = resolved.get("*");
    let mut seen = BTreeSet::new();
    let edited = section_re
        .replace_all(cloud, |caps: &Captures<'_>| {
            let name = &caps[2];
            seen.insert(name.to_owned());
            let merged = merge_time_map(wildcard, resolved.get(name));
            if merged.is_empty() {
                return caps[0].to_owned();
            }
            let body = row_re.replace_all(&caps[3], |row: &Captures<'_>| {
                let Ok(t_val) = row[2].parse::<f64>() else {
                    return row[0].to_owned();
                };
                let Some(&density) = merged.get(&text::format_number(t_val)) else {
                    return row[0].to_owned();
                };
                format!(
                    "{}{}{}{}{}{density:.6}",
                    &row[1], &row[2], &row[3], &row[4], &row[5]
                )
            });
            format!("{}{body}{}", &caps[1], &caps[4])
        })
        .into_owned();

    let missing: Vec<&str> = resolved
        .keys()
        .filter(|k| k.as_str() != "*" && !seen.contains(k.as_str()))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        return Err(Error::Invalid(format!(
            "cloudDensity：找不到云层配置：{}",
            missing.join(", ")
        )));
    }
    *cloud = edited;
    Ok(())
}

fn merge_time_map(
    wildcard: Option<&BTreeMap<String, f64>>,
    specific: Option<&BTreeMap<String, f64>>,
) -> Map<f64> {
    let mut merged = Map::new();
    for map in [wildcard, specific].into_iter().flatten() {
        for (k, &v) in map {
            merged.insert(k.clone(), v);
        }
    }
    merged
}

fn canonical_time_key(raw: &str) -> Result<String> {
    let val: f64 = raw
        .trim()
        .parse()
        .map_err(|_| Error::Invalid(format!("cloudDensity：无效的时间键 {raw}")))?;
    Ok(text::format_number(val))
}
