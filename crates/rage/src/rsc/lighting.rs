mod entities;
mod model;

use std::ops::Range;

use super::{Error, ResourceBody, meta::Meta, read_u16_le, read_u32_le, segment_size};

pub use entities::MapEntity;
pub use model::{DrawableLights, EmbeddedLight};

const ATTR: &str = "CLightAttrDef";
const COPY: [(&str, usize); 23] = [
    ("colour", 3),
    ("flashiness", 1),
    ("intensity", 4),
    ("flags", 4),
    ("timeFlags", 4),
    ("falloff", 4),
    ("falloffExponent", 4),
    ("shadowBlur", 1),
    ("volIntensity", 4),
    ("volSizeScale", 4),
    ("volOuterColour", 3),
    ("volOuterIntensity", 4),
    ("coronaSize", 4),
    ("volOuterExponent", 4),
    ("lightFadeDistance", 1),
    ("shadowFadeDistance", 1),
    ("specularFadeDistance", 1),
    ("volumetricFadeDistance", 1),
    ("shadowNearClip", 4),
    ("coronaIntensity", 4),
    ("coronaZBias", 4),
    ("coneInnerAngle", 4),
    ("coneOuterAngle", 4),
];

pub struct YmapLights {
    body: ResourceBody,
    system_len: usize,
    meta: Meta,
}

#[derive(Clone)]
pub struct MapLight {
    pub offset: usize,
    pub kind: u8,
    pub bone: u16,
    pub position: [f64; 3],
    pub colour: [u8; 3],
}

pub struct LightFields {
    position: usize,
    bone: usize,
    kind: usize,
    copy: [Range<usize>; COPY.len()],
}

pub struct DistantLights {
    positions: usize,
    colours: usize,
    pub count: usize,
    pub street_count: usize,
}

impl YmapLights {
    pub fn parse(raw: &[u8], system: u32, graphics: u32) -> Result<Self, Error> {
        let mut body = ResourceBody::decode(raw)?;
        let system_len = segment_size(system).min(body.data.len());
        body.data.truncate(system_len + segment_size(graphics));
        let meta = Meta::parse(&body.data[..system_len])?;
        Ok(Self {
            body,
            system_len,
            meta,
        })
    }

    pub fn fields(&self) -> Result<Option<LightFields>, Error> {
        if self.meta.field(ATTR, "colour").is_none() {
            return Ok(None);
        }
        let mut copy = std::array::from_fn(|_| 0..0);
        for ((name, len), range) in COPY.into_iter().zip(&mut copy) {
            let start = self.meta.require(ATTR, name)?;
            *range = start..start + len;
        }
        Ok(Some(LightFields {
            position: self.meta.require(ATTR, "posn")?,
            bone: self.meta.require(ATTR, "boneTag")?,
            kind: self.meta.require(ATTR, "lightType")?,
            copy,
        }))
    }

    pub fn lights(&self, fields: &LightFields) -> Result<Vec<MapLight>, Error> {
        let data = self.sys();
        self.meta
            .items(ATTR)
            .map(|offset| {
                Ok(MapLight {
                    offset,
                    kind: bytes::<1>(data, offset + fields.kind)?[0],
                    bone: read_u16_le(data, offset + fields.bone)?,
                    position: xyz(data, offset + fields.position)?,
                    colour: self.colour(fields, offset)?,
                })
            })
            .collect()
    }

    pub fn colour(&self, fields: &LightFields, at: usize) -> Result<[u8; 3], Error> {
        bytes(self.sys(), at + fields.copy[0].start)
    }

    pub fn attributes(&self, fields: &LightFields, at: usize) -> Result<Vec<u8>, Error> {
        let mut output = Vec::new();
        for range in &fields.copy {
            output.extend_from_slice(section(self.sys(), at, range)?);
        }
        Ok(output)
    }

    pub fn set_attributes(
        &mut self,
        fields: &LightFields,
        at: usize,
        mut source: &[u8],
    ) -> Result<(), Error> {
        for range in &fields.copy {
            let Some((value, tail)) = source.split_at_checked(range.len()) else {
                return Err(Error::Format("灯光属性大小无效".into()));
            };
            write(self.sys_mut(), at + range.start, value)?;
            source = tail;
        }
        Ok(())
    }

    pub fn set_colour(
        &mut self,
        fields: &LightFields,
        at: usize,
        rgb: [u8; 3],
        scale: Option<f64>,
    ) -> Result<(), Error> {
        let data = self.sys_mut();
        write(data, at + fields.copy[0].start, &rgb)?;
        if let Some(scale) = scale {
            let intensity = at + fields.copy[2].start;
            let scaled = (float(data, intensity)? * scale) as f32;
            write(data, intensity, &scaled.to_le_bytes())?;
        }
        Ok(())
    }

    pub fn distant(&self) -> Result<DistantLights, Error> {
        let name = "CDistantLODLight";
        let data = self.sys();
        let map = self
            .meta
            .items("CMapData")
            .next()
            .ok_or_else(|| Error::Format("Meta 缺少 CMapData".into()))?;
        let at = map + self.meta.require("CMapData", "DistantLODLightsSOA")?;
        let (positions, count) = self
            .meta
            .array(data, at + self.meta.require(name, "position")?)?;
        let (colours, colour_count) = self
            .meta
            .array(data, at + self.meta.require(name, "RGBI")?)?;
        if count > colour_count {
            return Err(Error::Format("远景灯光 RGBI 数组长度不足".into()));
        }
        Ok(DistantLights {
            positions,
            colours,
            count,
            street_count: usize::from(read_u16_le(
                data,
                at + self.meta.require(name, "numStreetLights")?,
            )?),
        })
    }

    pub fn pack(self) -> Result<Vec<u8>, Error> {
        self.body.encode()
    }

    fn sys(&self) -> &[u8] {
        &self.body.data[..self.system_len]
    }

    fn sys_mut(&mut self) -> &mut [u8] {
        &mut self.body.data[..self.system_len]
    }
}

impl DistantLights {
    pub fn point(&self, map: &YmapLights, index: usize) -> Result<([f64; 3], u32), Error> {
        let data = map.sys();
        Ok((
            xyz(data, self.positions + index * 12)?,
            read_u32_le(data, self.colours + index * 4)?,
        ))
    }

    pub fn set(&self, map: &mut YmapLights, index: usize, rgbi: u32) -> Result<(), Error> {
        write(map.sys_mut(), self.colours + index * 4, &rgbi.to_le_bytes())
    }
}

fn section<'a>(data: &'a [u8], at: usize, range: &Range<usize>) -> Result<&'a [u8], Error> {
    data.get(at + range.start..at + range.end)
        .ok_or_else(|| outside(at))
}

fn outside(at: usize) -> Error {
    Error::Format(format!("灯光数据越界：{at}"))
}

fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N], Error> {
    section(data, at, &(0..N))?
        .try_into()
        .map_err(|_| outside(at))
}

fn write(data: &mut [u8], at: usize, value: &[u8]) -> Result<(), Error> {
    data.get_mut(at..at + value.len())
        .ok_or_else(|| outside(at))?
        .copy_from_slice(value);
    Ok(())
}

fn float(data: &[u8], at: usize) -> Result<f64, Error> {
    Ok(f64::from(f32::from_le_bytes(bytes(data, at)?)))
}

fn xyz(data: &[u8], at: usize) -> Result<[f64; 3], Error> {
    Ok([float(data, at)?, float(data, at + 4)?, float(data, at + 8)?])
}
