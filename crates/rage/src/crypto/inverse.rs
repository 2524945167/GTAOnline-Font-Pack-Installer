use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock},
};

use super::{NgKeys, lanes};

type Inverses = BTreeMap<[u8; 32], Option<Arc<[Word]>>>;
static INVERSES: OnceLock<Mutex<Inverses>> = OnceLock::new();

pub(super) fn cached(keys: &NgKeys) -> Option<Arc<[Word]>> {
    INVERSES
        .get_or_init(Mutex::default)
        .lock()
        .ok()?
        .entry(keys.table_digest)
        .or_insert_with(|| solve(keys).map(Arc::from))
        .clone()
}

pub(super) struct Word {
    center: u32,
    projections: Box<[[u32; 256]; 4]>,
    inverse: [[u8; 256]; 4],
}

#[derive(Clone, Copy, Default)]
struct Pivot {
    bits: u32,
    code: u32,
}

impl Word {
    pub(super) fn decode(&self, value: u32) -> [u8; 4] {
        let bytes = (value ^ self.center).to_le_bytes();
        let code = self
            .projections
            .iter()
            .zip(bytes)
            .fold(0, |acc, (table, byte)| acc ^ table[usize::from(byte)]);
        std::array::from_fn(|index| self.inverse[index][usize::from(code.to_le_bytes()[index])])
    }
}

fn solve(keys: &NgKeys) -> Option<Vec<Word>> {
    (0..17)
        .flat_map(|round| {
            lanes(round)
                .iter()
                .map(move |positions| solve_word(positions.map(|lane| keys.table(round, lane))))
        })
        .collect()
}

fn reduce(basis: &[Pivot; 32], mut bits: u32) -> (u32, u32) {
    let mut code = 0;
    for index in (0..32).rev() {
        if bits & (1 << index) != 0 {
            bits ^= basis[index].bits;
            code ^= basis[index].code;
        }
    }
    (bits, code)
}

fn solve_word(tables: [&[u32]; 4]) -> Option<Word> {
    let mut basis = [Pivot::default(); 32];
    let mut inverse = [[0; 256]; 4];
    let mut center = 0;
    for (lane, table) in tables.iter().enumerate() {
        center ^= table[0];
        let mut rank = 0;
        for &value in &table[1..] {
            let (bits, code) = reduce(&basis, value ^ table[0]);
            if bits != 0 {
                if rank == 8 {
                    return None;
                }
                basis[(31 - bits.leading_zeros()) as usize] = Pivot {
                    bits,
                    code: code ^ (1 << (lane * 8 + rank)),
                };
                rank += 1;
            }
        }
        if rank != 8 {
            return None;
        }
        let mut seen = [false; 256];
        for (index, &value) in (0u8..=255).zip(*table) {
            let (_, code) = reduce(&basis, value ^ table[0]);
            let component = usize::from(code.to_le_bytes()[lane]);
            if code & !(255 << (lane * 8)) != 0 || seen[component] {
                return None;
            }
            seen[component] = true;
            inverse[lane][component] = index;
        }
    }
    let mut projections = Box::new([[0; 256]; 4]);
    for (lane, table) in projections.iter_mut().enumerate() {
        for (value, cell) in (0u32..=255).zip(table) {
            *cell = reduce(&basis, value << (lane * 8)).1;
        }
    }
    Some(Word {
        center,
        projections,
        inverse,
    })
}
