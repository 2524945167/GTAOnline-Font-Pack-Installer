mod pso_floats;
mod pso_mul;

pub(super) use pso_floats::PsoFloats;
pub(super) use pso_mul::PsoMul;

use engine::ops::{Ctx, Error, Result};
use rage::pso::Pso;

use crate::support::{Map, Targets};

pub(super) type PsoConfig = Map<Targets<f32>>;

pub(super) fn apply_pso_floats(
    cfg: &PsoConfig,
    cx: &mut Ctx<'_, '_>,
    multiply: bool,
) -> Result<()> {
    let label = if multiply { "psoMul" } else { "psoFloats" };
    for (path, structs) in cfg {
        if !cx.has_original(path)? {
            return Err(Error::Invalid(format!("{label}：{path} 不在原版归档中")));
        }
        let bytes = cx.read(path)?;
        let mut doc =
            Pso::parse(&bytes).map_err(|err| Error::Invalid(format!("{label}：{path}：{err}")))?;
        for (struct_name, fields) in structs {
            let pairs: Vec<(&str, f32)> = fields.iter().map(|(k, &v)| (k.as_str(), v)).collect();
            let count = if multiply {
                doc.mul_floats(struct_name, &pairs)
            } else {
                doc.set_floats(struct_name, &pairs)
            }
            .map_err(|err| Error::Invalid(format!("{label}：{path}：{err}")))?;
            if count == 0 {
                return Err(Error::Invalid(format!(
                    "{label}：{path} 不包含结构块 {struct_name}"
                )));
            }
        }
        cx.edit(path, doc.into_bytes())?;
    }
    Ok(())
}
