use crate::crypto::joaat;

use super::{ATTR, Error, YmapLights, read_u32_le, xyz};

const ENTITY: &str = "CEntityDef";
const EFFECT: &str = "CExtensionDefLightEffect";

pub struct MapEntity {
    pub archetype: u32,
    pub position: [f64; 3],
    pub offset: usize,
}

impl YmapLights {
    pub fn entities(&self) -> Result<Vec<MapEntity>, Error> {
        let Some(archetype) = self.meta.field(ENTITY, "archetypeName") else {
            return Ok(Vec::new());
        };
        let position = self.meta.require(ENTITY, "position")?;
        let data = self.sys();
        self.meta
            .items(ENTITY)
            .map(|offset| {
                Ok(MapEntity {
                    offset,
                    archetype: read_u32_le(data, offset + archetype)?,
                    position: xyz(data, offset + position)?,
                })
            })
            .collect()
    }

    pub fn attached_lights(&self, entity: &MapEntity) -> Result<Vec<usize>, Error> {
        let (Some(instances), Some(width)) =
            (self.meta.field(EFFECT, "instances"), self.meta.width(ATTR))
        else {
            return Ok(Vec::new());
        };
        let extensions = entity.offset + self.meta.require(ENTITY, "extensions")?;
        let data = self.sys();
        let (base, count) = self.meta.array(data, extensions)?;
        let mut lights = Vec::new();
        for i in 0..count {
            let reference = read_u32_le(data, base + i * 8)?;
            if self.meta.block_name(reference) == Some(joaat(EFFECT.as_bytes())) {
                let at = self.meta.block_at(reference)? + instances;
                let (base, count) = self.meta.array(data, at)?;
                lights.extend((0..count).map(|i| base + i * width));
            }
        }
        Ok(lights)
    }
}
