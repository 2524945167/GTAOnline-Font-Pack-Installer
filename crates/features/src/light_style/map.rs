mod lamps;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
};

use engine::ops::{Ctx, Result};
use indexmap::IndexMap;
use rage::{
    rpf::{Archive, ChangeSet, normalize_path},
    rsc::{Error, MapLight, YmapLights},
};

use super::{
    Config,
    archives::{Sources, format_error, maps, read_map, relative, resource},
    colour::{Cool, Rgb, luma, pale},
    fixed, vote,
};

pub use lamps::LampPositions;
use lamps::{Catalog, LampKind};

type ColourKey = (u8, Rgb);
type PositionKey = (u8, u16, [String; 3]);

struct ReferenceLight {
    light: MapLight,
    attributes: Vec<u8>,
}

#[derive(Default)]
pub struct ReferenceLights(HashMap<String, Vec<ReferenceLight>>);

impl ReferenceLights {
    pub fn load(paths: &[PathBuf], sources: &Sources) -> Result<Self> {
        let mut values = HashMap::new();
        for path in paths {
            let archive = sources.open(path)?;
            for entry in maps(&archive, "") {
                let map = read_map(entry)?;
                let name = entry.entry().name().to_ascii_lowercase();
                let lights = reference_lights(&map).map_err(|err| format_error(entry, err))?;
                values.insert(name, lights);
            }
        }
        Ok(Self(values))
    }

    fn get(&self, name: &str) -> Option<&[ReferenceLight]> {
        self.0
            .get(name)
            .or_else(|| {
                let original = name
                    .strip_prefix("hei_")
                    .or_else(|| name.strip_prefix("apa_"))?;
                self.0.get(original)
            })
            .map(Vec::as_slice)
    }
}

fn reference_lights(map: &YmapLights) -> std::result::Result<Vec<ReferenceLight>, Error> {
    let Some(fields) = map.fields()? else {
        return Ok(Vec::new());
    };
    map.lights(&fields)?
        .into_iter()
        .map(|light| {
            let attributes = map.attributes(&fields, light.offset)?;
            Ok(ReferenceLight { light, attributes })
        })
        .collect()
}

#[derive(Default)]
struct Votes<'a>(HashMap<ColourKey, IndexMap<&'a [u8], (usize, &'a ReferenceLight)>>);

impl<'a> Votes<'a> {
    fn record(&mut self, key: ColourKey, source: &'a ReferenceLight) {
        let votes = self.0.entry(key).or_default();
        let (count, value) = votes.entry(&source.attributes).or_insert((0, source));
        *count += 1;
        *value = source;
    }

    fn learn(self) -> HashMap<ColourKey, &'a ReferenceLight> {
        self.0
            .into_iter()
            .filter_map(|(key, counts)| Some((key, *vote(&counts)?)))
            .collect()
    }
}

pub fn apply(
    sources: &Sources,
    cfg: &Config,
    reference: ReferenceLights,
    cx: &mut Ctx<'_, '_>,
) -> Result<LampPositions> {
    let lod = cfg
        .lod_targets
        .iter()
        .map(|path| normalize_path(path))
        .collect::<std::result::Result<HashSet<_>, _>>()?;
    let mut positions = LampPositions::default();
    let mut votes = Votes::default();
    let catalog = Catalog::new(cfg.lamp_extra);
    sources.walk(cx, &lod, |archive, path| {
        for entry in maps(archive, path) {
            let map = read_map(entry)?;
            for entity in map.entities().map_err(|err| format_error(entry, err))? {
                if let Some(kind) = catalog.classify(entity.archetype) {
                    positions.push(kind, entity.position);
                }
            }
            let name = entry.entry().name().to_ascii_lowercase();
            if let Some(reference) = reference.get(&name) {
                learn(&map, reference, &mut votes).map_err(|err| format_error(entry, err))?;
            }
        }
        Ok(None)
    })?;
    let edits = Edits {
        cfg,
        catalog,
        reference: &reference,
        fallback: votes.learn(),
    };
    sources.walk(cx, &lod, |archive, path| edits.container(archive, path))?;
    Ok(positions)
}

fn learn<'a>(
    map: &YmapLights,
    reference: &'a [ReferenceLight],
    votes: &mut Votes<'a>,
) -> std::result::Result<(), Error> {
    if let Some(fields) = map.fields()? {
        let own = map.lights(&fields)?;
        for (light, matching) in own.iter().zip(match_lights(&own, reference)) {
            if let Some(source) = matching {
                votes.record((light.kind, light.colour), source);
            }
        }
    }
    Ok(())
}

fn match_lights<'a>(
    own: &[MapLight],
    reference: &'a [ReferenceLight],
) -> Vec<Option<&'a ReferenceLight>> {
    if own.len() == reference.len()
        && own.iter().zip(reference).all(|(a, b)| {
            a.kind == b.light.kind
                && a.bone == b.light.bone
                && a.position
                    .into_iter()
                    .zip(b.light.position)
                    .all(|(a, b)| (a - b).abs() < 0.02)
        })
    {
        return reference.iter().map(Some).collect();
    }
    let mut pool: HashMap<PositionKey, VecDeque<&ReferenceLight>> = HashMap::new();
    for light in reference {
        pool.entry(position_key(&light.light))
            .or_default()
            .push_back(light);
    }
    own.iter()
        .map(|light| {
            pool.get_mut(&position_key(light))
                .and_then(VecDeque::pop_front)
        })
        .collect()
}

fn position_key(light: &MapLight) -> PositionKey {
    (light.kind, light.bone, fixed(light.position, 2))
}

struct Edits<'a> {
    cfg: &'a Config,
    catalog: Catalog,
    reference: &'a ReferenceLights,
    fallback: HashMap<ColourKey, &'a ReferenceLight>,
}

impl Edits<'_> {
    fn container(&self, archive: &Archive, path: &str) -> Result<Option<ChangeSet>> {
        let mut changes = ChangeSet::default();
        let mut changed = false;
        for entry in maps(archive, path) {
            let map = read_map(entry)?;
            let name = entry.entry().name().to_ascii_lowercase();
            if let Some(bytes) = self
                .style(map, &name)
                .map_err(|err| format_error(entry, err))?
            {
                changes.put(relative(entry), resource(entry, bytes)?)?;
                changed = true;
            }
        }
        Ok(changed.then_some(changes))
    }

    fn style(
        &self,
        mut map: YmapLights,
        name: &str,
    ) -> std::result::Result<Option<Vec<u8>>, Error> {
        let Some(fields) = map.fields()? else {
            return Ok(None);
        };
        let mut changed = false;
        let reference = self.reference.get(name);
        let all = self.cfg.cool.as_ref().is_some_and(|cool| cool.all);
        if reference.is_some() || all {
            let lights = map.lights(&fields)?;
            let matches = reference.map(|reference| match_lights(&lights, reference));
            for (index, light) in lights.iter().enumerate() {
                let source = matches.as_ref().and_then(|matches| {
                    matches[index]
                        .or_else(|| self.fallback.get(&(light.kind, light.colour)).copied())
                });
                if let Some(source) = source {
                    map.set_attributes(&fields, light.offset, &source.attributes)?;
                    changed = true;
                }
                let colour = source.map_or(light.colour, |source| source.light.colour);
                if (all || colour != light.colour)
                    && let Some((rgb, scale)) = self
                        .cfg
                        .cool
                        .as_ref()
                        .and_then(|cool: &Cool| cool.warm(colour))
                {
                    map.set_colour(&fields, light.offset, rgb, Some(scale))?;
                    changed = true;
                }
            }
        }
        changed |= self.recolour_entities(&mut map, &fields)?;
        if changed {
            Ok(Some(map.pack()?))
        } else {
            Ok(None)
        }
    }

    fn recolour_entities(
        &self,
        map: &mut YmapLights,
        fields: &rage::rsc::LightFields,
    ) -> std::result::Result<bool, Error> {
        let mut changed = false;
        let probe = self
            .cfg
            .probe
            .as_ref()
            .and_then(|probe| Some((probe, probe.map?)));
        if self.cfg.lamp.is_none() && probe.is_none() {
            return Ok(false);
        }
        let (mut street, mut extra, mut fixture, mut probes) = (
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        for entity in map.entities()? {
            if self.cfg.lamp.is_some()
                && let Some(kind) = self.catalog.classify(entity.archetype)
            {
                let offsets = map.attached_lights(&entity)?;
                match kind {
                    LampKind::Street => street.extend(offsets),
                    LampKind::Extra(_) => extra.extend(offsets),
                    LampKind::Fixture => fixture.extend(offsets),
                }
            }
            if let Some((probe, _)) = probe
                && probe.contains(entity.position)
            {
                probes.extend(map.attached_lights(&entity)?);
            }
        }
        if let Some(to) = self.cfg.lamp {
            for (offsets, force) in [(street, true), (extra, true), (fixture, false)] {
                for offset in offsets {
                    let rgb = map.colour(fields, offset)?;
                    if rgb != to && (force || pale(rgb)) {
                        map.set_colour(fields, offset, to, Some(luma(rgb) / luma(to)))?;
                        changed = true;
                    }
                }
            }
        }
        if let Some((_, to)) = probe {
            for offset in probes {
                map.set_colour(fields, offset, to, None)?;
                changed = true;
            }
        }
        Ok(changed)
    }
}
