import s from "./Chips.module.css";

export interface Chip {
  id: string;
  label: string;
  checked: boolean;
  tip?: string;
}

/** Tick boxes drawn as a wrapping row of pills. */
export function Chips({ items, onToggle }: { items: Chip[]; onToggle(id: string, on: boolean): void }) {
  return (
    <div className={s.chips}>
      {items.map((c) => (
        <label key={c.id} className={s.chip} data-tip={c.tip}>
          <input type="checkbox" checked={c.checked} onChange={(e) => onToggle(c.id, e.target.checked)} />
          {c.label}
        </label>
      ))}
    </div>
  );
}
