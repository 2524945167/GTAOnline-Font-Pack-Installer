//! RPF name hashes and in-memory NG keys.

mod inverse;

use std::{
    env,
    fs::{self, File},
    io,
    path::Path,
    sync::{Arc, OnceLock},
};

use sha2::{Digest, Sha256};

use crate::io::{le32, read_exact_at};

const NAMES: [&str; 3] = [
    "gtav_hash_lut.dat",
    "gtav_ng_key.dat",
    "gtav_ng_decrypt_tables.dat",
];
const LUT_SIZE: usize = 256;
const KEY_SIZE: usize = 101 * 17 * 16;
const TABLE_SIZE: usize = 17 * 16 * 256 * 4;
const PAYLOAD: usize = LUT_SIZE + KEY_SIZE + TABLE_SIZE;
const FOOTER: u64 = 64;
const ROUND_A: [[usize; 4]; 4] = [[0, 1, 2, 3], [4, 5, 6, 7], [8, 9, 10, 11], [12, 13, 14, 15]];
const ROUND_B: [[usize; 4]; 4] = [[0, 7, 10, 13], [1, 4, 11, 14], [2, 5, 8, 15], [3, 6, 9, 12]];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("读取 NG 密钥失败：{0}")]
    Io(#[from] io::Error),
    #[error("内嵌 NG 密钥尾块无效")]
    Footer,
    #[error("内嵌 NG 密钥 SHA-256 不匹配")]
    Checksum,
    #[error("NG 密钥数据长度不符：{0}")]
    Length(&'static str),
    #[error("NG 轮表不可逆")]
    Inverse,
}

/// Jenkins one-at-a-time over the input bytes. Normalize the case at the call site.
#[must_use]
pub fn joaat(bytes: &[u8]) -> u32 {
    mix_name(bytes.iter().copied())
}

fn mix_name(bytes: impl Iterator<Item = u8>) -> u32 {
    let hash = bytes
        .fold(0u32, |hash, byte| {
            let hash = hash.wrapping_add(u32::from(byte)).wrapping_mul(1025);
            hash ^ (hash >> 6)
        })
        .wrapping_mul(9);
    (hash ^ (hash >> 11)).wrapping_mul(32769)
}

pub struct NgKeys {
    lut: [u8; LUT_SIZE],
    keys: Vec<u32>,
    tables: Vec<u32>,
    table_digest: [u8; 32],
    inverse: OnceLock<Option<Arc<[inverse::Word]>>>,
}

impl NgKeys {
    pub fn from_container(path: impl AsRef<Path>) -> Result<Self, Error> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let start = size
            .checked_sub(FOOTER + PAYLOAD as u64)
            .ok_or(Error::Footer)?;
        let mut footer = [0; FOOTER as usize];
        read_exact_at(&file, size - FOOTER, &mut footer)?;
        if &footer[..16] != b"GTA5FONTKEYS191!"
            || le32(&footer[16..]) != 1
            || le32(&footer[20..]) as usize != PAYLOAD
        {
            return Err(Error::Footer);
        }
        let mut bytes = vec![0; PAYLOAD];
        read_exact_at(&file, start, &mut bytes)?;
        if Sha256::digest(&bytes)[..] != footer[24..56] {
            return Err(Error::Checksum);
        }
        let (lut, rest) = bytes.split_at(LUT_SIZE);
        let (keys, tables) = rest.split_at(KEY_SIZE);
        Self::from_parts(lut, keys, tables)
    }

    pub fn from_directory(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        Self::from_parts(
            &fs::read(path.join(NAMES[0]))?,
            &fs::read(path.join(NAMES[1]))?,
            &fs::read(path.join(NAMES[2]))?,
        )
    }

    pub fn from_environment() -> Result<Self, Error> {
        if let Some(path) = env::var_os("GTAV_KEYS") {
            return Self::from_directory(path);
        }
        let appdata =
            env::var_os("APPDATA").ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Self::from_directory(Path::new(&appdata).join("RPFView/keys"))
    }

    fn from_parts(lut: &[u8], keys: &[u8], tables: &[u8]) -> Result<Self, Error> {
        let lut = lut.try_into().map_err(|_| Error::Length(NAMES[0]))?;
        if keys.len() != KEY_SIZE {
            return Err(Error::Length(NAMES[1]));
        }
        if tables.len() != TABLE_SIZE {
            return Err(Error::Length(NAMES[2]));
        }
        Ok(Self {
            lut,
            keys: keys
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_le_bytes)
                .collect(),
            tables: tables
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_le_bytes)
                .collect(),
            table_digest: Sha256::digest(tables).into(),
            inverse: OnceLock::new(),
        })
    }

    #[must_use]
    pub fn name_hash(&self, name: &[u8]) -> u32 {
        mix_name(name.iter().map(|&byte| self.lut[usize::from(byte)]))
    }

    #[must_use]
    pub fn key_index(&self, name: &[u8], size: u64) -> usize {
        (self
            .name_hash(name)
            .wrapping_add(size as u32)
            .wrapping_add(61)
            % 101) as usize
    }

    pub fn decrypt(&self, bytes: &mut [u8], name: &[u8], size: u64) {
        let key = self.key_index(name, size) * 68;
        for block in bytes.as_chunks_mut::<16>().0 {
            let mut next = [0; 16];
            for round in 0..17 {
                for (word, positions) in lanes(round).iter().enumerate() {
                    let value = positions
                        .iter()
                        .fold(self.keys[key + round * 4 + word], |v, &i| {
                            v ^ self.table(round, i)[usize::from(block[i])]
                        });
                    next[word * 4..word * 4 + 4].copy_from_slice(&value.to_le_bytes());
                }
                block.copy_from_slice(&next);
            }
        }
    }

    pub fn encrypt(&self, bytes: &mut [u8], name: &[u8], size: u64) -> Result<(), Error> {
        if bytes.len() < 16 {
            return Ok(());
        }
        let table = self
            .inverse
            .get_or_init(|| inverse::cached(self))
            .as_ref()
            .ok_or(Error::Inverse)?;
        let key = self.key_index(name, size) * 68;
        for block in bytes.as_chunks_mut::<16>().0 {
            let mut next = [0; 16];
            for round in (0..17).rev() {
                for (word, positions) in lanes(round).iter().enumerate() {
                    let index = round * 4 + word;
                    let value = le32(&block[word * 4..]) ^ self.keys[key + index];
                    let decoded = table[index].decode(value);
                    for (&position, byte) in positions.iter().zip(decoded) {
                        next[position] = byte;
                    }
                }
                block.copy_from_slice(&next);
            }
        }
        Ok(())
    }

    fn table(&self, round: usize, lane: usize) -> &[u32] {
        let start = (round * 16 + lane) * 256;
        &self.tables[start..start + 256]
    }
}

fn lanes(round: usize) -> &'static [[usize; 4]; 4] {
    if round < 2 || round == 16 {
        &ROUND_A
    } else {
        &ROUND_B
    }
}

#[cfg(test)]
pub(crate) use tests::test_keys;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hashes() {
        assert_eq!(joaat(b"adder"), 0xb779_a091);
        assert_eq!(joaat(b"weapon_pistol"), 0x1b06_d571);
        assert_eq!(joaat(b""), 0);
    }

    pub(crate) fn test_keys() -> NgKeys {
        let mut tables = Vec::new();
        for round in 0..17 {
            for lane in 0..16 {
                let column = lanes(round)
                    .iter()
                    .find_map(|w| w.iter().position(|&n| n == lane))
                    .expect("lane");
                for value in 0..256u32 {
                    tables.extend(((value ^ 0x5a) << (column * 8)).to_le_bytes());
                }
            }
        }
        NgKeys::from_parts(&[0; LUT_SIZE], &vec![0x2a; KEY_SIZE], &tables).expect("keys")
    }

    #[test]
    fn ng_round_trip_preserves_tail() {
        let keys = test_keys();
        let input: Vec<_> = (0..99u8).collect();
        let mut data = input.clone();
        keys.encrypt(&mut data, b"update.rpf", 512)
            .expect("encrypt");
        assert_ne!(&data[..96], &input[..96]);
        assert_eq!(&data[96..], &input[96..]);
        keys.decrypt(&mut data, b"update.rpf", 512);
        assert_eq!(data, input);
    }
}
