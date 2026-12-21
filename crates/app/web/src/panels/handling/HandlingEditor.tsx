import { ChevronDown } from "lucide-react";
import { useMemo, useState } from "react";
import { t } from "../../i18n";
import { FieldRow } from "./FieldRow";
import s from "./HandlingEditor.module.css";
import {
  type Edit,
  type Edits,
  type FieldState,
  fieldStates,
  type HandlingCatalog,
  type HandlingVehicle,
  withEdit,
} from "./model";
import { SwitchRow } from "./SwitchRow";
import type { Wording } from "./wording";

interface Props {
  catalog: HandlingCatalog;
  vehicles: HandlingVehicle[];
  edits: Edits;
  words: Wording;
  onEdit(edits: Edits): void;
}

/** Numbers of the selected vehicles or weapons, grouped; the less used ones fold away. */
export function HandlingEditor({ catalog, vehicles, edits, words, onEdit }: Props) {
  const [more, setMore] = useState(false);
  const states = useMemo(() => fieldStates(catalog, vehicles, edits), [catalog, vehicles, edits]);
  const change = (fieldId: string, edit: Edit | undefined) =>
    onEdit(withEdit(edits, vehicles.map((v) => v.id), fieldId, edit));
  const advanced = states.filter((f) => !f.field.common);
  const advancedEdited = advanced.filter((f) => f.edited).length;

  const sections = (rows: FieldState[]) =>
    catalog.groups.map((group) => {
      const own = rows.filter((f) => f.field.group === group.id);
      if (!own.length) return null;
      return (
        <section key={group.id} className={s.group}>
          <h4>{t(group.name)}</h4>
          {own.map((f) => {
            const Row = f.field.switch ? SwitchRow : FieldRow;
            return (
              <Row key={f.field.id} state={f} words={words} onEdit={(edit) => change(f.field.id, edit)} />
            );
          })}
        </section>
      );
    });

  return (
    <div className={s.scroll}>
      {sections(states.filter((f) => f.field.common))}
      {advanced.length > 0 && (
        <button type="button" className={s.more} aria-expanded={more} onClick={() => setMore(!more)}>
          {t("高级参数")}
          <small>
            {advancedEdited ? t("{0} 项，已改 {1} 项", advanced.length, advancedEdited) : t("{0} 项", advanced.length)}
          </small>
          <ChevronDown />
        </button>
      )}
      {more && sections(advanced)}
    </div>
  );
}
