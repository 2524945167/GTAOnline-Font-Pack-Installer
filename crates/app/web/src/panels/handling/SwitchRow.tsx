import { Switch } from "../../components/Switch";
import { t } from "../../i18n";
import type { RowProps } from "./FieldRow";
import s from "./FieldRow.module.css";
import { fieldName } from "./model";

export function SwitchRow({ state, onEdit }: RowProps) {
  const { field, stock, result, edited } = state;
  const change = (on: boolean) => {
    const value = on ? 1 : 0;
    onEdit(stock.every((old) => old === value) ? undefined : { set: value });
  };
  return (
    <div className={`${s.row} ${edited ? s.edited : ""}`}>
      <div className={s.meta}>
        <span>{fieldName(field)}</span>
        {field.tip && <small>{t(field.tip)}</small>}
      </div>
      <div className={s.toggle}>
        <Switch checked={result.every((v) => v === 1)} onChange={change} label={fieldName(field)} />
      </div>
    </div>
  );
}
