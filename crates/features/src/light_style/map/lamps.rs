use std::collections::{HashMap, HashSet};

use rage::crypto::joaat;

const INDUSTRIAL: &str = "01a 01b 01c 02a 02b 02c 03a 03b 03c 04 05";
const OLD: &str = "01a 01b 01c";
const WALL: &str = "01a 02a 03a 03b 04a 05a 05c 06a 07a 08a 09a 09b 09c 09d 10a 10b 10c 11 12 12a 13a 14a 14b 15a 16a 16b 16c 16d 16e 17a 17b 18a 19a 20a 21 22";

const FIXTURES: &str = "prop_walllight_ld_01 prop_walllight_ld_01b prop_chall_lamp_01 prop_chall_lamp_01n prop_chall_lamp_02 prop_barebulb_01 prop_construcionlamp_01 prop_snow_streetlight01 prop_snow_streetlight_01_frag_ prop_snow_wall_light_15a prop_snow_wall_light_09a";

pub enum LampKind {
    Street,
    Fixture,
    Extra(usize),
}

pub struct Catalog {
    street: HashSet<u32>,
    fixture: HashSet<u32>,
    extra: HashMap<u32, usize>,
}

impl Catalog {
    pub fn new(use_extra: bool) -> Self {
        let street = hashes("prop_streetlight_", "01 01b 02 03 03b 03c 03d 03e 04 05 05_b 06 07a 07b 08 09 10 11a 11b 11c 12a 12b 14a 15a 16a")
            .chain(hashes("prop_traffic_", "01a 01b 01d 03a 03b")).collect();
        let fixture = hashes("prop_ind_light_", INDUSTRIAL)
            .chain(hashes("prop_wall_light_", WALL))
            .chain(hashes("prop_oldlight_", OLD))
            .chain(hashes("", FIXTURES))
            .collect();
        let mut extra = HashMap::new();
        if use_extra {
            for (group, prefix, names) in [
                (0, "prop_ind_light_", INDUSTRIAL),
                (1, "prop_oldlight_", OLD),
                (
                    1,
                    "prop_worklight_",
                    "01a 01a_l1 02a 03a 03b 04a 04b 04b_l1 04c 04c_l1 04d 04d_l1",
                ),
                (1, "", "prop_construcionlamp_01"),
                (2, "prop_bollard_", "01a 01b 01c 02a 02b 02c 03a 04 05"),
                (3, "prop_wall_light_", "09a 09b 09c 09d"),
                (4, "prop_telegraph_", "01a 01b 01c 01d 01e 01f 01g"),
                (
                    4,
                    "",
                    "prop_tram_pole_single01 prop_tram_pole_single02 cs2_railway_brg11lamp",
                ),
            ] {
                extra.extend(hashes(prefix, names).map(|name| (name, group)));
            }
        }
        Self {
            street,
            fixture,
            extra,
        }
    }

    pub fn classify(&self, hash: u32) -> Option<LampKind> {
        if self.street.contains(&hash) {
            Some(LampKind::Street)
        } else if let Some(&group) = self.extra.get(&hash) {
            Some(LampKind::Extra(group))
        } else {
            self.fixture.contains(&hash).then_some(LampKind::Fixture)
        }
    }
}

fn hashes<'a>(prefix: &'a str, names: &'a str) -> impl Iterator<Item = u32> + 'a {
    names
        .split_ascii_whitespace()
        .map(move |name| joaat(format!("{prefix}{name}").as_bytes()))
}

type Point = [f64; 3];

#[derive(Default)]
pub struct LampPositions {
    street: Heads,
    fixture: Heads,
    extra: [Heads; 5],
}

impl LampPositions {
    pub fn push(&mut self, kind: LampKind, point: Point) {
        let heads = match kind {
            LampKind::Street => &mut self.street,
            LampKind::Fixture => &mut self.fixture,
            LampKind::Extra(group) => &mut self.extra[group],
        };
        heads.0.entry(cell(point)).or_default().push(point);
    }

    pub fn street(&self, point: Point) -> bool {
        self.street.contains(point, 1.0, 4.5, 14.0)
    }

    pub fn fixture(&self, point: Point) -> bool {
        self.fixture.contains(point, -1.5, 4.5, 14.0)
    }

    pub fn extra(&self, point: Point) -> bool {
        self.extra
            .iter()
            .zip([
                (3.0, 30.0),
                (3.0, 14.0),
                (2.0, 3.0),
                (6.0, 3.0),
                (6.0, 14.0),
            ])
            .any(|(heads, (radius, top))| heads.contains(point, -1.5, radius, top))
    }
}

#[derive(Default)]
struct Heads(HashMap<(i32, i32), Vec<Point>>);

fn cell([x, y, _]: Point) -> (i32, i32) {
    ((x / 8.0).floor() as i32, (y / 8.0).floor() as i32)
}

impl Heads {
    fn contains(&self, point: Point, bottom: f64, radius: f64, top: f64) -> bool {
        let [x, y, z] = point;
        let (cx, cy) = cell(point);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if self.0.get(&(cx + dx, cy + dy)).is_some_and(|points| {
                    points.iter().any(|&[a, b, c]| {
                        (x - a).hypot(y - b) <= radius && (bottom..=top).contains(&(z - c))
                    })
                }) {
                    return true;
                }
            }
        }
        false
    }
}
