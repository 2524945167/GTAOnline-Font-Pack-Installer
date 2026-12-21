import { useMemo } from "react";
import { t } from "../../i18n";
import { fieldName, fieldStates, formatRange, type HandlingCatalog, type HandlingVehicle } from "./model";
import s from "./StockTable.module.css";

/** Every original number of the selected vehicles or weapons, read-only. */
export function StockTable({ catalog, vehicles }: { catalog: HandlingCatalog; vehicles: HandlingVehicle[] }) {
  const states = useMemo(() => fieldStates(catalog, vehicles, {}).filter((f) => !f.field.only), [catalog, vehicles]);
  return (
    <div className={s.scroll}>
      <table className={s.table}>
        {catalog.groups.map((group) => {
          const rows = states.filter((f) => f.field.group === group.id);
          if (!rows.length) return null;
          return (
            <tbody key={group.id}>
              <tr>
                <th colSpan={3}>{t(group.name)}</th>
              </tr>
              {rows.map(({ field, stock }) => (
                <tr key={field.id} data-tip={field.tip && t(field.tip)}>
                  <td>{fieldName(field)}</td>
                  <td className={s.id}>{field.id}</td>
                  <td className={s.value}>{formatRange(stock)}</td>
                </tr>
              ))}
            </tbody>
          );
        })}
      </table>
    </div>
  );
}
