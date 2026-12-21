import { RotateCcw } from "lucide-react";
import { type KeyboardEvent, useState } from "react";
import { Segmented } from "../../components/Segmented";
import { t } from "../../i18n";
import s from "./FieldRow.module.css";
import { amountOf, type Edit, type FieldState, fieldName, formatRange, MAX_FACTOR, type Mode, modeOf } from "./model";
import type { Wording } from "./wording";

export interface RowProps {
  state: FieldState;
  words: Wording;
  onEdit(edit: Edit | undefined): void;
}

export function FieldRow({ state, words, onEdit }: RowProps) {
  const { field, stock, result, edit, edited } = state;
  const zeros = stock.filter((v) => v === 0).length;
  const [mode, setMode] = useState<Mode>(edit ? modeOf(edit) : zeros === stock.length ? "set" : "mul");
  const [draft, setDraft] = useState(edit ? String(amountOf(edit)) : "");

  const [min, max] = mode === "mul" ? [0, MAX_FACTOR] : [field.min, field.max];
  const inRange = (v: number) => v >= min && v <= max;
  const empty = draft.trim() === "";
  const invalid = !empty && !inRange(Number(draft));

  const change = (value: string) => {
    setDraft(value);
    const next = Number(value);
    const usable = value.trim() !== "" && inRange(next);
    onEdit(usable ? (mode === "mul" ? { mul: next } : { set: next }) : undefined);
  };
  const reset = () => change("");
  const nudge = (e: KeyboardEvent) => {
    const sign = { ArrowUp: 1, ArrowDown: -1 }[e.key];
    if (!sign) return;
    e.preventDefault();
    const from = empty ? (mode === "mul" ? 1 : stock[0]) : Number(draft);
    const next = from + sign * (mode === "mul" ? 0.05 : field.step);
    if (!Number.isNaN(next)) change(String(Number(Math.min(max, Math.max(min, next)).toFixed(6))));
  };

  return (
    <div className={`${s.row} ${edited ? s.edited : ""}`}>
      <div className={s.meta}>
        <span>{fieldName(field)}</span>
        {field.tip && <small>{t(field.tip)}</small>}
        <small className={s.values}>
          {t("原值")} <b>{formatRange(stock)}</b>
          {edited > 0 && (
            <>
              {" → "}
              <b className={s.result}>{formatRange(result)}</b>
            </>
          )}
        </small>
        {invalid && <small className={s.bad}>{t("需要在 {0} 到 {1} 之间", min, max)}</small>}
        {!invalid && !empty && mode === "mul" && zeros > 0 && (
          <small className={s.warn}>{words.zeros(zeros)}</small>
        )}
      </div>
      <Segmented
        label={t("修改方式")}
        value={mode}
        options={[
          { id: "mul", label: t("倍率") },
          { id: "set", label: t("数值") },
        ]}
        onChange={(next) => {
          setMode(next as Mode);
          reset();
        }}
      />
      <label className={`${s.input} ${invalid ? s.inputBad : ""}`}>
        <input
          inputMode="decimal"
          aria-label={fieldName(field)}
          value={draft}
          placeholder={edit === null ? t("多个值") : mode === "mul" ? "1" : t("原值")}
          onChange={(e) => change(e.target.value)}
          onKeyDown={nudge}
        />
        {mode === "mul" && <span>×</span>}
      </label>
      <button
        type="button"
        className={s.reset}
        disabled={!edited && empty}
        data-tip={t("恢复原值")}
        aria-label={t("恢复原值")}
        onClick={reset}
      >
        <RotateCcw />
      </button>
    </div>
  );
}
