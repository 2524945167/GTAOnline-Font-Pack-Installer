import visualv from "../assets/visualv.png";
import s from "./Segmented.module.css";

export interface Segment {
  id: string;
  label: string;
  disabled?: boolean;
  tip?: string;
  brand?: string;
}

const LOGOS: Record<string, string> = { visualv };

interface Props {
  value: string | undefined;
  options: Segment[];
  onChange(id: string): void;
  label: string;
}

/** Inline radio group; long lists wrap onto further rows instead of scrolling. */
export function Segmented({ value, options, onChange, label }: Props) {
  return (
    <div className={s.group} role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          role="radio"
          aria-checked={o.id === value}
          className={s.item}
          disabled={o.disabled}
          data-tip={o.tip}
          data-brand={o.brand}
          onClick={() => o.id !== value && onChange(o.id)}
        >
          {o.id === value && o.brand && LOGOS[o.brand] ? <img src={LOGOS[o.brand]} alt={o.label} /> : <span>{o.label}</span>}
        </button>
      ))}
    </div>
  );
}
