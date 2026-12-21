import { t } from "../../i18n";
import { useStore } from "../../state/store";
import {
  countSelected,
  customColorsOf,
  findBadStyleCars,
  findParamByType,
  isParamKitSelected,
  stylesOf,
} from "./helpers";
import { useTrafficStore } from "./store";

/** Why the vehicle settings stop installing (no vehicles picked, invalid colours), or null. */
export function vehicleBlocker(): string | null {
  const { st, model, params } = useStore.getState();
  if (!st || !model) return null;

  const traffic = useTrafficStore.getState();
  const activeVehicleParams = st.kits
    .filter((k) => model.sel.has(k.id))
    .flatMap((k) => k.params ?? [])
    .filter((p) => p.type === "vehicles");

  if (activeVehicleParams.length && !traffic.catalog) {
    traffic.loadCatalog();
  }

  for (const p of activeVehicleParams) {
    if (countSelected(p, params[p.id], traffic.catalog) < (p.min ?? 1)) {
      return `${p.label}：${t("至少要选 1 辆车")}`;
    }
  }

  const styParam = findParamByType(st.kits, "vehicleStyles");
  if (styParam && isParamKitSelected(st.kits, model.sel, styParam)) {
    const styles = stylesOf(params, styParam);
    if (Object.keys(styles).length && !traffic.appearance) {
      traffic.loadAppearance();
    }
    const ccParam = findParamByType(st.kits, "vehicleColors");
    const bad = findBadStyleCars(styles, customColorsOf(params, ccParam), traffic.appearance);
    if (bad.length) {
      return `${bad.length} ${t("辆车的颜色无效")}`;
    }
  }

  return null;
}
