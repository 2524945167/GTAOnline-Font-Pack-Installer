// Files the online asset check compares. Shown as a warning, never enforced.

const EXACT = [
  "common/data/clouds.xml",
  "common/data/cloudkeyframes.xml",
  "common/data/visualsettings.dat",
  "common/data/gameconfig.xml",
  "common/data/weaponarchetypes.meta",
  "common/data/levels/gta5/weather.xml",
  "common/data/levels/gta5/time.xml",
  "common/data/levels/gta5/gta5.meta",
  "common/data/levels/gta5/vehicles.meta",
  "common/data/levels/gta5/vfx.dat",
  "common/data/levels/stripped/stripped.meta",
  "common/data/timecycle/timecycle_mods_5.xml",
  "x64/data/effects/ptfxassetinfo.ymt",
  "x64/data/effects/vfxpedinfo.ymt",
  "x64/data/effects/vfxvehicleinfo.ymt",
];
const PREFIX = [
  "common/data/materials/",
  "common/data/contentpatch",
  "common/data/ai/pedaccuracy",
  "common/data/ai/vehiclelayouts",
  "common/data/ai/scenarios",
  "common/data/effects/entityfx",
  "common/data/effects/explosionfx",
  "common/data/effects/ptxclipregions",
  "common/data/effects/scriptfx",
  "common/data/effects/weaponfx",
  "x64/data/levels/",
  "x64/data/startup",
  "x64/data/streaming",
  "x64/data/default",
  "x64/levels/gta5/cloudhats/",
];
const SUSPECT = ["common/data/ai/vehiclemodelsets", "common/data/levels/gta5/popcycle", "dlclist.xml", "water.xml"];

/** "lock" when the path is proven to break online play, "suspect" when only suspected. */
export function onlineRisk(path: string): "lock" | "suspect" | null {
  const p = path.toLowerCase().replaceAll("\\", "/");
  if (p.endsWith(".ysc")) return "lock";
  const rel = p.replace(/^.*?\.rpf\//, "");
  if (EXACT.includes(rel) || PREFIX.some((x) => rel.startsWith(x))) return "lock";
  if (SUSPECT.some((x) => p.includes(x)) || p.endsWith("_metadata.rpf")) return "suspect";
  return null;
}
