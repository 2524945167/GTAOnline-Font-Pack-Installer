import { SlidersHorizontal } from "lucide-react";
import { useEffect } from "react";
import type { Param } from "../../api/types";
import { Button } from "../../components/Button";
import { t } from "../../i18n";
import { useStore } from "../../state/store";
import { catalogOf, countSelected, findParamByType, findVehicleParams, stylesOf } from "./helpers";
import { useTrafficStore } from "./store";
import { TrafficDialog } from "./TrafficDialog";
import s from "./VehicleParam.module.css";

export function VehicleParam({ param }: { param: Param }) {
  const st = useStore((x) => x.st);
  const rawValue = useStore((x) => x.params[param.id]);
  const params = useStore((x) => x.params);
  const catalog = useTrafficStore((x) => x.catalog);
  const openParamId = useTrafficStore((x) => x.openParamId);
  const loadCatalog = useTrafficStore((x) => x.loadCatalog);
  const openVehicles = useTrafficStore((x) => x.openVehicles);

  useEffect(() => {
    loadCatalog();
  }, [loadCatalog]);

  const kits = st?.kits ?? [];
  const view = catalogOf(param, catalog);
  const selectedCount = countSelected(param, rawValue, catalog);
  const totalCount = view ? view.list.filter((v) => !v.missing).length : null;
  const defaultLen = Array.isArray(param.default) ? param.default.length : 0;
  const fewWarning = selectedCount > 0 && selectedCount < 10 && defaultLen >= 10;
  const emptyError = selectedCount === 0 && (param.min ?? 1) >= 1;

  const isFirstVehicleParam = findVehicleParams(kits)[0]?.id === param.id;
  const styParam = findParamByType(kits, "vehicleStyles");
  const styledCount = isFirstVehicleParam ? Object.keys(stylesOf(params, styParam)).length : 0;

  return (
    <>
      <div className={s.row}>
        <div className={s.meta}>
          <span className={s.label}>{param.label}</span>
          <small className={s.summary}>
            <span>
              {t("已选")} <b className={s.count}>{selectedCount}</b>
              {totalCount !== null ? ` / ${totalCount}` : ""}
            </span>
            {fewWarning && (
              <>
                <span className={s.dot}>·</span>
                <span className={s.warn}>{t("车型较少，会自动放宽同款车数量")}</span>
              </>
            )}
            {emptyError && (
              <>
                <span className={s.dot}>·</span>
                <span className={s.bad}>{t("至少要选 1 辆车")}</span>
              </>
            )}
            {styledCount > 0 && (
              <>
                <span className={s.dot}>·</span>
                <span>
                  {t("外观")} {styledCount} {t("辆")}
                </span>
              </>
            )}
          </small>
        </div>
        <Button size="sm" onClick={() => openVehicles(param.id)}>
          <SlidersHorizontal />
          {t("编辑")}
        </Button>
      </div>
      {openParamId === param.id && <TrafficDialog param={param} />}
    </>
  );
}
