//! Shared VFS helpers and `extratitleupdatedata.meta` mounting for `mp2026_01` (`mountDlcPatch191`).

use engine::ops::{Ctx, Error, Result};
use rage::text;

const EXTRA_TITLE_UPDATE: &str = "update.rpf/common/data/extratitleupdatedata.meta";
const MP2026_MARKER: &str = "update:/dlc_patch/mp2026_01/";
const MP2026_MOUNT: &str = "<Item type=\"SExtraTitleUpdateMount\"><deviceName>dlc_mp2026_01:/</deviceName><path>update:/dlc_patch/mp2026_01/</path></Item></Mounts>";

/// Reads the current workspace view of `path` (staged/edited/original), returning `None` if absent.
pub fn read_optional(cx: &Ctx<'_, '_>, path: &str) -> Result<Option<Vec<u8>>> {
    match cx.read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(Error::Missing(_)) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Saves `bytes` to `path` matching Node `sav191`: edits when already present/staged, stages otherwise.
pub fn save_entry(cx: &mut Ctx<'_, '_>, path: &str, bytes: Vec<u8>) -> Result<()> {
    if cx.is_staged(path)? || cx.has_original(path)? {
        cx.edit(path, bytes)
    } else {
        cx.stage(path, bytes)
    }
}

/// Injects the `mp2026_01` mount entry into `extratitleupdatedata.meta` when needed (`mountDlcPatch191`).
pub fn mount_dlc_patch(pack: &str, cx: &mut Ctx<'_, '_>) -> Result<()> {
    if pack != "mp2026_01" {
        return Ok(());
    }
    let raw = cx.read(EXTRA_TITLE_UPDATE)?;
    let xml = text::latin1(&raw);
    if xml.contains(MP2026_MARKER) {
        return Ok(());
    }
    let next = xml.replacen("</Mounts>", MP2026_MOUNT, 1);
    if next == xml {
        return Err(Error::Invalid("DLC 挂载：找不到挂载节点".into()));
    }
    save_entry(cx, EXTRA_TITLE_UPDATE, text::encode_latin1(&next))
}
