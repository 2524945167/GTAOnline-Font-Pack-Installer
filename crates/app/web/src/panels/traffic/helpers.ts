import type { Kit, Localized, Param } from "../../api/types";
import { t, text } from "../../i18n";
import type {
  CatalogView,
  ColorSet,
  ColorSlot,
  CustomColor,
  PaletteColor,
  PaletteGroup,
  StyleMap,
  VehicleAppearance,
  VehicleCatalog,
  VehicleEntry,
  VehicleStyle,
} from "./types";

const OLD_DISPATCH_MODELS = ["police", "police2", "police3"] as const;
const DISPATCH_TOKEN = "dispatch_v2";
const FALLBACK_GROUPS: readonly [string, string][] = [
  ["metallic", "金属漆"],
  ["matte", "哑光"],
  ["metals", "金属"],
  ["chrome", "铬"],
  ["chameleon", "变色龙"],
  ["rare", "稀有色"],
];

export const COLOR_SLOTS = ["主色", "副色", "珠光", "轮毂"] as const;

export const isDispatchParam = (p: Param | undefined) => !!p && String(p.catalog ?? "").includes("dispatch");

export function catalogOf(p: Param | undefined, catalog: VehicleCatalog | null): CatalogView | null {
  if (!catalog) return null;
  if (isDispatchParam(p) && catalog.dispatch) {
    return {
      list: catalog.dispatch.vehicles,
      classes: catalog.dispatch.classes,
      key: (v) => v.dispatchClass ?? v.class,
      disp: true,
    };
  }
  return {
    list: catalog.vehicles,
    classes: catalog.classes,
    key: (v) => v.class,
    disp: false,
  };
}

/** Upgrades legacy 3-car dispatch defaults unless the explicit v2 token marks an intentional selection. */
export function normalizeSelection(p: Param | undefined, raw: unknown, catalog: VehicleCatalog | null): Set<string> {
  const list = Array.isArray(raw) ? (raw as string[]) : [];
  if (
    isDispatchParam(p) &&
    !list.includes(DISPATCH_TOKEN) &&
    list.length === 3 &&
    OLD_DISPATCH_MODELS.every((id) => list.includes(id)) &&
    catalog?.dispatch?.legacySelection?.defaults
  ) {
    return new Set(catalog.dispatch.legacySelection.defaults);
  }
  return new Set(list.filter((id) => id !== DISPATCH_TOKEN));
}

/** Preserves catalog order and re-adds the explicit v2 token when a dispatch pick happens to match the legacy 3 cars. */
export function orderSelection(selected: Set<string>, p: Param | undefined, catalog: VehicleCatalog | null): string[] {
  const view = catalogOf(p, catalog);
  const ordered = view
    ? view.list.filter((v) => selected.has(v.id)).map((v) => v.id)
    : [...selected].filter((id) => id !== DISPATCH_TOKEN);
  if (view?.disp && ordered.length === 3 && OLD_DISPATCH_MODELS.every((id) => selected.has(id))) {
    return [DISPATCH_TOKEN, ...ordered];
  }
  return ordered;
}

export function countSelected(p: Param | undefined, raw: unknown, catalog: VehicleCatalog | null): number {
  const selected = normalizeSelection(p, raw, catalog);
  const view = catalogOf(p, catalog);
  return view ? view.list.filter((v) => !v.missing && selected.has(v.id)).length : selected.size;
}

export function findVehicle(id: string, catalog: VehicleCatalog | null): VehicleEntry | undefined {
  return catalog?.vehicles.find((v) => v.id === id) ?? catalog?.dispatch?.vehicles.find((v) => v.id === id);
}

export const vehicleName = (id: string, catalog: VehicleCatalog | null) => text(findVehicle(id, catalog)?.name) || id;

export const findParamByType = (kits: Kit[], type: Param["type"]) =>
  kits.flatMap((k) => k.params ?? []).find((p) => p.type === type);

export const findVehicleParams = (kits: Kit[]) => kits.flatMap((k) => k.params ?? []).filter((p) => p.type === "vehicles");

export const isParamKitSelected = (kits: Kit[], sel: Set<string>, param: Param | undefined) =>
  !!param && kits.some((k) => sel.has(k.id) && k.params?.some((p) => p.id === param.id));

export const stylesOf = (params: Record<string, unknown>, styParam: Param | undefined): StyleMap =>
  ((styParam ? params[styParam.id] : null) as StyleMap | null) ?? {};

export const customColorsOf = (params: Record<string, unknown>, ccParam: Param | undefined): CustomColor[] =>
  ((ccParam ? params[ccParam.id] : null) as CustomColor[] | null) ?? [];

export function effectiveStyle(modelId: string, styles: StyleMap, appearance: VehicleAppearance) {
  const orig = appearance.vehicles[modelId] ?? {};
  const override = styles[modelId] ?? {};
  return {
    colors: (override.colors ?? orig.colors ?? []) as ColorSet[],
    liveries: override.liveries ?? [...Array(orig.liveries ?? 0).keys()],
    plates: override.plates ?? orig.plates ?? [0],
  };
}

/** Strips fields that match stock defaults so unchanged vehicles don't bloat saved params. */
export function cleanStyle(
  modelId: string,
  style: VehicleStyle | null | undefined,
  appearance: VehicleAppearance | null,
): VehicleStyle | null {
  if (!style) return null;
  const orig = appearance?.vehicles?.[modelId];
  const next: VehicleStyle = { ...style };
  if (orig) {
    if (next.colors && (!next.colors.length || JSON.stringify(next.colors) === JSON.stringify(orig.colors ?? []))) {
      delete next.colors;
    }
    if (next.liveries && JSON.stringify(next.liveries) === JSON.stringify([...Array(orig.liveries ?? 0).keys()])) {
      delete next.liveries;
    }
    if (next.plates && JSON.stringify(next.plates) === JSON.stringify(orig.plates ?? [0])) {
      delete next.plates;
    }
  }
  return Object.keys(next).length ? next : null;
}

export const paletteCss = (p: PaletteColor) => (p.ramp ? `linear-gradient(90deg,${p.ramp.join(",")})` : p.rgb);

export function paletteGroups(appearance: VehicleAppearance): PaletteGroup[] {
  if (appearance.groups) return appearance.groups;
  return FALLBACK_GROUPS.map(([id, name]) => ({
    id,
    name,
    items: appearance.palette.filter((p) => p.group === id).map((p) => ({ i: p.i, name: p.name })),
  }));
}

let cachedRowSource: VehicleAppearance | null = null;
let cachedRowMap = new Map<number, { name?: Localized; g: string }>();

/** Indexes palette colors once per appearance payload, preferring the classic group name on shared IDs. */
export function resolvePaletteRow(index: number, appearance: VehicleAppearance) {
  if (cachedRowSource !== appearance) {
    cachedRowSource = appearance;
    cachedRowMap = new Map();
    const groups = paletteGroups(appearance);
    const ordered = [...groups.filter((g) => g.id === "classic"), ...groups.filter((g) => g.id !== "classic")];
    for (const g of ordered) {
      for (const item of g.items) {
        if (!cachedRowMap.has(item.i)) cachedRowMap.set(item.i, { name: item.name, g: g.id });
      }
    }
  }
  return cachedRowMap.get(index);
}

export function groupLabel(name: Localized): string {
  return typeof name === "string" ? t(name) : text(name);
}

export interface DescribedColor {
  css: string;
  label: string;
  indexTag?: string;
  bad: boolean;
}

export function describeColor(
  slot: ColorSlot,
  customColors: CustomColor[],
  appearance: VehicleAppearance,
): DescribedColor {
  if (typeof slot === "string") {
    const found = customColors.find((c) => c.id === slot);
    if (!found) return { css: "transparent", label: t("无效的颜色"), bad: true };
    return { css: found.rgb, label: `${t("自定义")} ${found.rgb.toUpperCase()}`, bad: false };
  }
  const entry = appearance.palette[slot];
  if (!entry) return { css: "transparent", label: t("无效的颜色"), bad: true };
  const row = resolvePaletteRow(slot, appearance);
  const name = row?.name ?? entry.name;
  const group = row?.g ?? entry.group;
  if (!name) return { css: paletteCss(entry), label: `${t("稀有色")} #${slot}`, bad: false };
  return {
    css: paletteCss(entry),
    label: text(name),
    indexTag: group === "rare" ? `#${slot}` : undefined,
    bad: false,
  };
}

export function findBadStyleCars(
  styles: StyleMap,
  customColors: CustomColor[],
  appearance: VehicleAppearance | null,
): string[] {
  const customIds = new Set(customColors.map((c) => c.id));
  const paletteLen = appearance?.palette.length ?? 223;
  const valid = (c: ColorSlot) =>
    typeof c === "string" ? customIds.has(c) : Number.isInteger(c) && c >= 0 && c < paletteLen;
  return Object.entries(styles)
    .filter(([, s]) => s.colors && (!s.colors.length || s.colors.some((g) => !g.every(valid))))
    .map(([modelId]) => modelId);
}

export function customColorUsers(colorId: string, styles: StyleMap): string[] {
  return Object.entries(styles)
    .filter(([, s]) => s.colors?.some((g) => g.includes(colorId)))
    .map(([modelId]) => modelId);
}

export const newCustomColorId = () => ("c" + Date.now().toString(36) + Math.random().toString(36).slice(2, 8)).slice(0, 16);

export const hexToRgb = (h: string): [number, number, number] => [
  parseInt(h.slice(1, 3), 16) || 0,
  parseInt(h.slice(3, 5), 16) || 0,
  parseInt(h.slice(5, 7), 16) || 0,
];

export const rgbToHexLower = (rgb: number[]) =>
  "#" +
  rgb
    .slice(0, 3)
    .map((x) => Math.max(0, Math.min(255, Math.round(x))).toString(16).padStart(2, "0"))
    .join("");
