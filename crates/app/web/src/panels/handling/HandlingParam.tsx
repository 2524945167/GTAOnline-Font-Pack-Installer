import { SlidersHorizontal } from "lucide-react";
import { useState } from "react";
import type { Param } from "../../api/types";
import { Button } from "../../components/Button";
import { t } from "../../i18n";
import { useStore } from "../../state/store";
import s from "../traffic/VehicleParam.module.css";
import { HandlingDialog } from "./HandlingDialog";
import type { Edits } from "./model";
import { type StatKind, wording } from "./wording";

export function HandlingParam({ param, kind }: { param: Param; kind: StatKind }) {
  const edits = (useStore((x) => x.params[param.id]) ?? param.default) as Edits;
  const setParam = useStore((x) => x.setParam);
  const [open, setOpen] = useState(false);
  return (
    <div className={s.row}>
      <div className={s.meta}>
        <span className={s.label}>{param.label}</span>
        <small className={s.summary}>
          <span>
            {t("已改")} <b className={s.count}>{Object.keys(edits).length}</b> {wording(kind).unit}
          </span>
        </small>
      </div>
      <Button size="sm" onClick={() => setOpen(true)}>
        <SlidersHorizontal />
        {t("编辑")}
      </Button>
      {open && (
        <HandlingDialog
          kind={kind}
          title={param.label}
          initial={edits}
          onCancel={() => setOpen(false)}
          onDone={(next) => {
            setParam(param.id, next);
            setOpen(false);
          }}
        />
      )}
    </div>
  );
}
