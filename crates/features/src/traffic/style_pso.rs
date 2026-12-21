//! Base-game `carvariations.ymt` PSO appearance rewriting (`stylePso191`).

use std::collections::BTreeMap;

use engine::ops::{Error, Result};
use rage::pso::PsoBuilder;

use super::{catalog::joaat_lower, style_xml::style_plates};

const BLOCK_ROWS: u32 = 0x18ea_fea9;
const BLOCK_COLORS: u32 = 0x9988_5dd2;
const BLOCK_PLATES: u32 = 0x37f2_2dd2;
const ROW_STRIDE: usize = 96;
const COLOR_STRIDE: usize = 48;
const PLATE_STRIDE: usize = 16;

/// Resolved numeric appearance overrides ready for PSO/XML writing.
#[derive(Clone, Debug)]
pub struct ResolvedStyle {
    pub colors: Option<Vec<[u8; 4]>>,
    pub plates: Option<Vec<u8>>,
}

/// Applies resolved color and plate overrides to `carvariations.ymt` PSO.
/// Removes matched vehicle IDs from `styles`. Returns `Ok(None)` when unmodified.
pub fn patch_style_pso(
    source: &[u8],
    styles: &mut BTreeMap<String, ResolvedStyle>,
) -> Result<Option<Vec<u8>>> {
    let mut builder =
        PsoBuilder::parse(source).map_err(|e| Error::Invalid(format!("车辆外观：{e}")))?;
    let rows_id = builder
        .find_block_id(BLOCK_ROWS)
        .ok_or_else(|| Error::Invalid("车辆外观：carvariations.ymt 数据块布局无效".into()))?;
    let color_id = builder
        .find_block_id(BLOCK_COLORS)
        .ok_or_else(|| Error::Invalid("车辆外观：carvariations.ymt 数据块布局无效".into()))?;
    let plate_id = builder
        .find_block_id(BLOCK_PLATES)
        .ok_or_else(|| Error::Invalid("车辆外观：carvariations.ymt 数据块布局无效".into()))?;
    let rows_len = builder.block(rows_id).map_err(pso_err)?.data.len();
    if rows_len % ROW_STRIDE != 0 {
        return Err(Error::Invalid(
            "车辆外观：carvariations.ymt 数据块布局无效".into(),
        ));
    }

    let mut modified = false;
    for row in (0..rows_len).step_by(ROW_STRIDE) {
        let name_ptr = {
            let rows = &builder.block(rows_id).map_err(pso_err)?.data;
            u32_be(rows, row + 8)
        };
        let id = builder
            .cstr_at(name_ptr)
            .map_err(pso_err)?
            .to_ascii_lowercase();
        let Some(style) = styles.remove(&id) else {
            continue;
        };
        if let Some(colors) = &style.colors {
            apply_pso_colors(&mut builder, rows_id, color_id, row, colors)?;
        }
        if let Some(plates) = &style.plates {
            apply_pso_plates(&mut builder, rows_id, plate_id, row, plates)?;
        }
        modified = true;
    }

    if !modified {
        return Ok(None);
    }
    let rebuilt = builder.rebuild().map_err(pso_err)?;
    Ok(Some(rebuilt))
}

fn apply_pso_colors(
    builder: &mut PsoBuilder,
    rows_id: u32,
    color_id: u32,
    row: usize,
    colors: &[[u8; 4]],
) -> Result<()> {
    let (old_ptr, old_count) = {
        let rows = &builder.block(rows_id).map_err(pso_err)?.data;
        (u32_be(rows, row + 16), usize::from(u16_be(rows, row + 24)))
    };
    let old = if old_count > 0 {
        builder
            .slice_at(old_ptr, old_count * COLOR_STRIDE)
            .map_err(pso_err)?
            .to_vec()
    } else {
        Vec::new()
    };
    let mut allowed = [0u8; 30];
    for i in 0..old_count {
        for (j, slot) in allowed.iter_mut().enumerate() {
            if old[i * COLOR_STRIDE + 14 + j] != 0 {
                *slot = 1;
            }
        }
    }
    let has_allowed = allowed.iter().any(|&v| v != 0);
    let mut data = vec![0u8; colors.len() * COLOR_STRIDE];
    for (i, group) in colors.iter().enumerate() {
        let offset = i * COLOR_STRIDE;
        if !old.is_empty() {
            let src = if i < old_count { offset } else { 0 };
            data[offset..offset + COLOR_STRIDE].copy_from_slice(&old[src..src + COLOR_STRIDE]);
        }
        data[offset + 8..offset + 12].copy_from_slice(group);
        if has_allowed {
            data[offset + 14..offset + 44].copy_from_slice(&allowed);
        }
    }
    let ptr = builder.append(color_id, &data).map_err(pso_err)?;
    let count = u16::try_from(colors.len())
        .map_err(|_| Error::Invalid("车辆外观：颜色组数量溢出".into()))?;
    builder
        .write_array_header(rows_id, row + 16, ptr, count)
        .map_err(pso_err)
}

fn apply_pso_plates(
    builder: &mut PsoBuilder,
    rows_id: u32,
    plate_id: u32,
    row: usize,
    plates: &[u8],
) -> Result<()> {
    let mut data = vec![0u8; plates.len() * PLATE_STRIDE];
    for (i, (name, weight)) in style_plates(plates).into_iter().enumerate() {
        let at = i * PLATE_STRIDE;
        data[at + 8..at + 12].copy_from_slice(&joaat_lower(name).to_be_bytes());
        data[at + 12..at + 16].copy_from_slice(&weight.to_be_bytes());
    }
    let ptr = builder.append(plate_id, &data).map_err(pso_err)?;
    let count =
        u16::try_from(plates.len()).map_err(|_| Error::Invalid("车辆外观：车牌数量溢出".into()))?;
    builder
        .write_array_header(rows_id, row + 72, ptr, count)
        .map_err(pso_err)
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

fn pso_err(err: rage::pso::Error) -> Error {
    Error::Invalid(format!("车辆外观：{err}"))
}
