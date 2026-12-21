use super::{Error, bytes, float, write};
use crate::rsc::{ResourceBody, read_u16_le, read_u64_le, segment_size};

const WIDTH: usize = 0xa8;

pub struct DrawableLights {
    body: ResourceBody,
    system_len: usize,
}

pub struct EmbeddedLight {
    pub colour: [u8; 3],
    pub intensity: f64,
}

impl DrawableLights {
    pub fn parse(raw: &[u8], system: u32) -> Result<Self, Error> {
        let body = ResourceBody::decode(raw)?;
        let system_len = segment_size(system).min(body.data.len());
        Ok(Self { body, system_len })
    }

    pub fn edit(
        &mut self,
        edit: impl Fn(EmbeddedLight) -> Option<EmbeddedLight>,
    ) -> Result<bool, Error> {
        let data = &mut self.body.data[..self.system_len];
        let mut changed = false;
        for at in (0..data.len().saturating_sub(11)).step_by(8) {
            let Some((start, count)) = array(data, at)? else {
                continue;
            };
            for index in 0..count {
                let at = start + index * WIDTH;
                let light = EmbeddedLight {
                    colour: bytes(data, at + 0x18)?,
                    intensity: float(data, at + 0x1c)?,
                };
                if let Some(value) = edit(light) {
                    write(data, at + 0x18, &value.colour)?;
                    write(data, at + 0x1c, &(value.intensity as f32).to_le_bytes())?;
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    pub fn pack(self) -> Result<Vec<u8>, Error> {
        self.body.encode()
    }
}

fn array(data: &[u8], at: usize) -> Result<Option<(usize, usize)>, Error> {
    let pointer = read_u64_le(data, at)?;
    if pointer >> 28 != 5 {
        return Ok(None);
    }
    let start = (pointer - 0x5000_0000) as usize;
    let count = usize::from(read_u16_le(data, at + 8)?);
    let capacity = usize::from(read_u16_le(data, at + 10)?);
    if !(1..=80).contains(&count)
        || !(count..=200).contains(&capacity)
        || !start.is_multiple_of(16)
        || start + count * WIDTH > data.len()
    {
        return Ok(None);
    }
    for index in 0..count {
        let at = start + index * WIDTH;
        let intensity = float(data, at + 0x1c)?;
        if !matches!(data[at + 0x26], 1 | 2 | 4)
            || !(intensity > 0.0 && intensity < 1000.0)
            || !(0.1..1000.0).contains(&float(data, at + 0x2c)?)
            || [8, 12, 16]
                .into_iter()
                .any(|off| !float(data, at + off).is_ok_and(|v| v.abs() < 100.0))
        {
            return Ok(None);
        }
    }
    Ok(Some((start, count)))
}
