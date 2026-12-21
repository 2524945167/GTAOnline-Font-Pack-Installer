use std::{collections::HashMap, path::Path};

use engine::ops::{Ctx, Error, Result};
use indexmap::IndexMap;
use rage::{
    rpf::{ChangeSet, EntryRef, normalize_path},
    rsc::{DistantLights, YmapLights},
};

use super::{
    Config,
    archives::{Sources, format_error, maps, read_map, relative, repack_inner, resource},
    colour::{Rgb, luma, pale, tame},
    fixed,
    map::LampPositions,
    vote,
};

type Colours = HashMap<[String; 3], u32>;

pub fn apply(
    sources: &Sources,
    cfg: &Config,
    path: &Path,
    lamps: LampPositions,
    cx: &mut Ctx<'_, '_>,
) -> Result<()> {
    let donor = sources.open(path)?;
    let owner = cfg
        .lod_inner
        .as_deref()
        .map(normalize_path)
        .transpose()?
        .unwrap_or_default();
    if !donor.archives().any(|node| node.path() == owner) {
        return Err(Error::Missing(format!("{}: {owner}", path.display())));
    }
    let mut table = Colours::new();
    for entry in maps(&donor, &owner).filter(|entry| distant(*entry)) {
        let ymap = LodMap::read(entry)?;
        for i in 0..ymap.lights.count {
            let (position, raw) = ymap.point(i)?;
            table.insert(fixed(position, 1), raw);
        }
    }
    for target in &cfg.lod_targets {
        if cx.is_staged(target)? {
            return Err(Error::Invalid(format!("lightStyle：{target} 已有暂存归档")));
        }
        let update = cx.original_archive("update.rpf")?;
        let target = normalize_path(target)?;
        let inner = target
            .strip_prefix("update.rpf/")
            .ok_or_else(|| Error::Missing(target.clone()))?;
        let maps = maps(update, inner)
            .filter(|entry| distant(*entry))
            .map(LodMap::read)
            .collect::<Result<Vec<_>>>()?;
        let changes = style(maps, cfg, &lamps, &table)?;
        let bytes = repack_inner(update, inner, &changes, &sources.keys)?;
        cx.stage(&target, bytes)?;
    }
    Ok(())
}

fn distant(entry: EntryRef<'_>) -> bool {
    entry
        .entry()
        .name()
        .to_ascii_lowercase()
        .contains("distlodlights")
}

struct LodMap<'a> {
    entry: EntryRef<'a>,
    map: YmapLights,
    lights: DistantLights,
}

impl<'a> LodMap<'a> {
    fn read(entry: EntryRef<'a>) -> Result<Self> {
        let map = read_map(entry)?;
        let lights = map.distant().map_err(|err| format_error(entry, err))?;
        Ok(Self { entry, map, lights })
    }

    fn point(&self, index: usize) -> Result<([f64; 3], u32)> {
        self.lights
            .point(&self.map, index)
            .map_err(|err| format_error(self.entry, err))
    }
}

fn style(
    maps: Vec<LodMap<'_>>,
    cfg: &Config,
    lamps: &LampPositions,
    table: &Colours,
) -> Result<ChangeSet> {
    let learned = learn(&maps, table)?;
    let mut changes = ChangeSet::default();
    for mut map in maps {
        for i in 0..map.lights.count {
            let (point, raw) = map.point(i)?;
            let target = table
                .get(&fixed(point, 1))
                .or_else(|| learned.get(&raw))
                .copied();
            let value = restyle(cfg, lamps, point, raw, target, i < map.lights.street_count);
            map.lights
                .set(&mut map.map, i, value)
                .map_err(|err| format_error(map.entry, err))?;
        }
        let bytes = map.map.pack().map_err(|err| format_error(map.entry, err))?;
        changes.put(relative(map.entry), resource(map.entry, bytes)?)?;
    }
    Ok(changes)
}

fn learn(maps: &[LodMap<'_>], table: &Colours) -> Result<HashMap<u32, u32>> {
    let mut votes = HashMap::<u32, IndexMap<u32, (usize, u32)>>::new();
    for map in maps {
        for i in 0..map.lights.count {
            let (position, raw) = map.point(i)?;
            if let Some(&value) = table.get(&fixed(position, 1)) {
                votes
                    .entry(raw)
                    .or_default()
                    .entry(value)
                    .or_insert((0, value))
                    .0 += 1;
            }
        }
    }
    Ok(votes
        .into_iter()
        .filter_map(|(raw, counts)| Some((raw, *vote(&counts)?)))
        .collect())
}

fn restyle(
    cfg: &Config,
    lamps: &LampPositions,
    point: [f64; 3],
    raw: u32,
    target: Option<u32>,
    street: bool,
) -> u32 {
    let mut value = target.unwrap_or(raw);
    let tint = raw & 0xff_ffff != value & 0xff_ffff;
    if let Some(cool) = &cfg.cool
        && (cool.all || tint)
        && let Some((colour, scale)) = cool.warm(rgb(value))
    {
        value = rgbi(f64::from(value >> 24) * scale, colour);
    }
    let source = rgb(value);
    if let Some(to) = cfg.lamp
        && source != to
        && (street
            || lamps.street(point)
            || (tame(source) && lamps.extra(point))
            || (pale(source) && lamps.fixture(point)))
    {
        value = rgbi(f64::from(value >> 24) * luma(source) / luma(to), to);
    }
    if let Some(probe) = &cfg.probe
        && let Some(to) = probe.lod
        && probe.contains(point)
    {
        value = rgbi(f64::from(value >> 24), to);
    }
    value
}

fn rgb(value: u32) -> Rgb {
    let [_, red, green, blue] = value.to_be_bytes();
    [red, green, blue]
}

fn rgbi(intensity: f64, [red, green, blue]: Rgb) -> u32 {
    u32::from_be_bytes([intensity.round().clamp(1.0, 255.0) as u8, red, green, blue])
}
