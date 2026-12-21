//! `popgroups.ymt` PSO array rebuilding (`popGroups191`).

use engine::ops::{Error, Result};
use rage::pso::{MAX_BLOCK_SIZE, PsoBuilder, decode_ptr, encode_ptr};

const STRUCT_MODEL: u32 = 0xe5a7_d184;
const STRUCT_GROUP: u32 = 0x5b3d_c36a;
const STRUCT_ROOT: u32 = 0x2c0a_e035;
const GROUP_STRIDE: usize = 40;
const MODEL_STRIDE: usize = 24;

/// Rebuilds the `CPopModelAndVariations` block in `popgroups.ymt`.
/// Returns `Ok(None)` when no group changed, or `Ok(Some(bytes))` with rebuilt PSIN/PMAP + verbatim PSCH.
pub fn rewrite_pop_groups<F>(bytes: &[u8], mut fill: F) -> Result<Option<Vec<u8>>>
where
    F: FnMut(u32) -> Option<Vec<u32>>,
{
    let mut builder = PsoBuilder::parse(bytes).map_err(|_| err("popgroups.ymt: not a PSO file"))?;
    let (model_id, group_id, veh_first, veh_last) = validate_layout(&builder)?;

    let group_data = builder.block(group_id).map_err(pso_err)?.data.clone();
    let model_data = builder.block(model_id).map_err(pso_err)?.data.clone();
    let mut new_entries: Vec<(usize, Vec<u8>)> =
        Vec::with_capacity(group_data.len() / GROUP_STRIDE);
    let mut used = 0usize;
    let mut changed = false;

    for off in (0..group_data.len()).step_by(GROUP_STRIDE) {
        let ptr = u32_be(&group_data, off + 16);
        let count = usize::from(u16_be(&group_data, off + 24));
        used += count;
        let old = slice_group_models(&model_data, model_id, ptr, count)?;
        let is_vehicle = off >= veh_first && off < veh_last;
        let name = u32_be(&group_data, off + 8);
        let hashes = if is_vehicle { fill(name) } else { None };
        let next_data = if let Some(hashes) = hashes {
            changed = true;
            encode_models(hashes)
        } else {
            old.to_vec()
        };
        new_entries.push((off, next_data));
    }

    if used * MODEL_STRIDE != model_data.len() {
        return Err(err("popgroups.ymt: model block is shared with other data"));
    }
    if !changed {
        return Ok(None);
    }
    rebuild_model_block(&mut builder, model_id, group_id, new_entries).map(Some)
}

fn rebuild_model_block(
    builder: &mut PsoBuilder,
    model_id: u32,
    group_id: u32,
    new_entries: Vec<(usize, Vec<u8>)>,
) -> Result<Vec<u8>> {
    let total_len: usize = new_entries.iter().map(|(_, d)| d.len()).sum();
    if total_len >= MAX_BLOCK_SIZE {
        return Err(err("popgroups.ymt: too many models"));
    }
    let mut combined = Vec::with_capacity(total_len);
    let mut cursor = 0usize;
    for (off, data) in new_entries {
        let count = u16::try_from(data.len() / MODEL_STRIDE)
            .map_err(|_| err("popgroups.ymt: too many models"))?;
        let ptr = if count == 0 {
            0
        } else {
            encode_ptr(model_id, cursor).map_err(pso_err)?
        };
        builder
            .write_array_header(group_id, off + 16, ptr, count)
            .map_err(pso_err)?;
        cursor += data.len();
        combined.extend_from_slice(&data);
    }
    builder.replace_block(model_id, combined).map_err(pso_err)?;
    builder.rebuild_tail(model_id).map_err(pso_err)
}

fn validate_layout(builder: &PsoBuilder) -> Result<(u32, u32, usize, usize)> {
    if builder.psin_section().offset != 0 {
        return Err(err("popgroups.ymt: not a PSO file"));
    }
    let model_ids = builder.find_block_ids(STRUCT_MODEL);
    let group_ids = builder.find_block_ids(STRUCT_GROUP);
    if model_ids.len() != 1 || group_ids.len() != 1 {
        return Err(err("popgroups.ymt: unexpected block layout"));
    }
    let model_id = model_ids[0];
    let group_id = group_ids[0];
    let model = builder.block(model_id).map_err(pso_err)?;
    if model_id as usize != builder.blocks().len()
        || (model.orig_offset as usize) + (model.orig_len as usize) != builder.psin_section().len
    {
        return Err(err("popgroups.ymt: unexpected block layout"));
    }
    let root = builder.block(builder.root_block()).map_err(pso_err)?;
    if root.name_hash != STRUCT_ROOT || root.data.len() < 34 {
        return Err(err("popgroups.ymt: root is not CPopGroupList"));
    }
    let veh_ptr = u32_be(&root.data, 24);
    let veh_count = usize::from(u16_be(&root.data, 32));
    let (veh_blk, veh_first) =
        decode_ptr(veh_ptr).ok_or_else(|| err("popgroups.ymt: unexpected block layout"))?;
    if veh_blk != group_id {
        return Err(err("popgroups.ymt: unexpected block layout"));
    }
    let veh_last = veh_first + veh_count * GROUP_STRIDE;
    Ok((model_id, group_id, veh_first, veh_last))
}

fn slice_group_models(model_data: &[u8], model_id: u32, ptr: u32, count: usize) -> Result<&[u8]> {
    if count == 0 {
        return Ok(&[]);
    }
    let (blk, off) =
        decode_ptr(ptr).ok_or_else(|| err("popgroups.ymt: models outside the model block"))?;
    if blk != model_id {
        return Err(err("popgroups.ymt: models outside the model block"));
    }
    let end = off + count * MODEL_STRIDE;
    model_data
        .get(off..end)
        .ok_or_else(|| err("popgroups.ymt: unexpected block layout"))
}

fn encode_models(hashes: Vec<u32>) -> Vec<u8> {
    let mut buf = vec![0u8; hashes.len() * MODEL_STRIDE];
    for (i, hash) in hashes.into_iter().enumerate() {
        let at = i * MODEL_STRIDE + 8;
        buf[at..at + 4].copy_from_slice(&hash.to_be_bytes());
    }
    buf
}

fn u16_be(bytes: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_be(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn err(msg: &str) -> Error {
    Error::Invalid(msg.into())
}

fn pso_err(error: rage::pso::Error) -> Error {
    Error::Invalid(error.to_string())
}
