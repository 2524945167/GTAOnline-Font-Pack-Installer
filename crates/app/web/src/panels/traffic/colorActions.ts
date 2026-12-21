import { t } from "../../i18n";
import { useStore } from "../../state/store";
import { cleanStyle, customColorUsers, customColorsOf, findParamByType, stylesOf } from "./helpers";
import type { ColorSet, ColorSlot, StyleMap, VehicleAppearance } from "./types";

/** Deletes a custom color, reverting stock-based color sets and removing added ones that referenced it. */
export function deleteCustomColorFromParams(
  id: string,
  appearance: VehicleAppearance | null,
  onNeedAppearance: () => void,
): boolean {
  const { st, params, setParam, notify } = useStore.getState();
  const kits = st?.kits ?? [];
  const styParam = findParamByType(kits, "vehicleStyles");
  const ccParam = findParamByType(kits, "vehicleColors");
  if (!ccParam) return false;
  const styles = stylesOf(params, styParam);
  const users = customColorUsers(id, styles);
  if (users.length && styParam) {
    if (!appearance) {
      onNeedAppearance();
      notify(t("正在读取外观数据…"));
      return false;
    }
    const nextAll: StyleMap = { ...styles };
    for (const m of users) {
      const entry = nextAll[m];
      if (!entry?.colors) continue;
      const orig = appearance.vehicles?.[m]?.colors ?? [];
      const nextColors: ColorSet[] = [];
      entry.colors.forEach((group, gi) => {
        if (!group.includes(id)) {
          nextColors.push([...group] as ColorSet);
          return;
        }
        if (gi < orig.length) {
          nextColors.push(group.map((slot, si) => (slot === id ? (orig[gi]?.[si] ?? 0) : slot)) as ColorSet);
        }
      });
      const cleaned = cleanStyle(m, { ...entry, colors: nextColors }, appearance);
      if (cleaned) nextAll[m] = cleaned;
      else delete nextAll[m];
    }
    setParam(styParam.id, nextAll);
  }
  setParam(
    ccParam.id,
    customColorsOf(params, ccParam).filter((c) => c.id !== id),
  );
  return true;
}

/** Replaces every reference to a custom color across vehicle styles, then removes that color. */
export function replaceCustomColorInParams(
  id: string,
  replacement: ColorSlot,
  appearance: VehicleAppearance | null,
): void {
  const { st, params, setParam } = useStore.getState();
  const kits = st?.kits ?? [];
  const styParam = findParamByType(kits, "vehicleStyles");
  const ccParam = findParamByType(kits, "vehicleColors");
  if (styParam) {
    const nextAll: StyleMap = {};
    for (const [m, entry] of Object.entries(stylesOf(params, styParam))) {
      const updated = entry.colors
        ? {
            ...entry,
            colors: entry.colors.map((group) => group.map((c) => (c === id ? replacement : c)) as ColorSet),
          }
        : entry;
      const cleaned = cleanStyle(m, updated, appearance);
      if (cleaned) nextAll[m] = cleaned;
    }
    setParam(styParam.id, nextAll);
  }
  if (ccParam) {
    setParam(
      ccParam.id,
      customColorsOf(params, ccParam).filter((c) => c.id !== id),
    );
  }
}
