import { ChevronLeft } from "lucide-react";
import type { Param } from "../../api/types";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { t, text } from "../../i18n";
import { useStore } from "../../state/store";
import { AppearanceEditor } from "./AppearanceEditor";
import { CustomColorsEditor } from "./CustomColorsEditor";
import { catalogOf, countSelected, customColorsOf, findParamByType, findVehicle } from "./helpers";
import { useTrafficStore } from "./store";
import s from "./TrafficDialog.module.css";
import { VehiclePickerBody } from "./VehiclePickerBody";

export function TrafficDialog({ param }: { param: Param }) {
  const st = useStore((x) => x.st);
  const params = useStore((x) => x.params);
  const catalog = useTrafficStore((x) => x.catalog);
  const appearance = useTrafficStore((x) => x.appearance);
  const view = useTrafficStore((x) => x.view);
  const vehicleId = useTrafficStore((x) => x.vehicleId);
  const backToVehicles = useTrafficStore((x) => x.backToVehicles);
  const backFromColors = useTrafficStore((x) => x.backFromColors);
  const finish = useTrafficStore((x) => x.finish);
  const cancelLayer = useTrafficStore((x) => x.cancelLayer);

  const kits = st?.kits ?? [];
  const ccParam = findParamByType(kits, "vehicleColors");
  const catView = catalogOf(param, catalog);
  const selectedCount = countSelected(param, params[param.id], catalog);
  const totalCount = catView ? catView.list.filter((v) => !v.missing).length : null;

  let titleNode = <span className={s.titleText}>{param.label}</span>;
  let subtitleNode =
    totalCount !== null ? (
      <span className={s.sub}>
        {t("已选")} <b className={s.num}>{selectedCount}</b> / {totalCount}
      </span>
    ) : (
      <span className={s.sub}>{t("正在读取车辆列表…")}</span>
    );

  if (view === "appearance" && vehicleId) {
    const car = findVehicle(vehicleId, catalog);
    const make = text(car?.make);
    titleNode = (
      <span className={s.titleRow}>
        <Button size="sm" variant="ghost" className={s.backBtn} aria-label={t("返回")} onClick={backToVehicles}>
          <ChevronLeft />
        </Button>
        <span className={s.titleText}>{text(car?.name) || vehicleId}</span>
      </span>
    );
    subtitleNode = <span className={s.sub}>{[make, vehicleId].filter(Boolean).join(" · ")}</span>;
  } else if (view === "colors") {
    const colors = customColorsOf(params, ccParam);
    const max = appearance?.custom?.max ?? 32;
    titleNode = (
      <span className={s.titleRow}>
        <Button size="sm" variant="ghost" className={s.backBtn} aria-label={t("返回")} onClick={backFromColors}>
          <ChevronLeft />
        </Button>
        <span className={s.titleText}>{ccParam?.label ?? t("自定义")}</span>
      </span>
    );
    subtitleNode = (
      <span className={s.sub}>
        <b className={s.num}>{colors.length}</b> / {max}
      </span>
    );
  }

  return (
    <Dialog
      open
      width={860}
      onClose={cancelLayer}
      title={titleNode}
      subtitle={subtitleNode}
      actions={
        <>
          <Button onClick={cancelLayer}>{t("取消")}</Button>
          <Button variant="primary" onClick={finish}>
            {t("完成")}
          </Button>
        </>
      }
    >
      <div className={s.shell}>
        {view === "vehicles" && <VehiclePickerBody param={param} />}
        {view === "appearance" && vehicleId && <AppearanceEditor vehicleId={vehicleId} />}
        {view === "colors" && <CustomColorsEditor />}
      </div>
    </Dialog>
  );
}
