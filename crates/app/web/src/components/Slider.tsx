import * as Radix from "@radix-ui/react-slider";
import s from "./Slider.module.css";

interface Props {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  unit?: string;
  fallback?: number;
  onChange(v: number): void;
}

const show = (v: number, step: number) => (Number.isInteger(v) ? String(v) : v.toFixed(step < 0.5 ? 2 : 1));

export function Slider({ label, value, min, max, step, unit, fallback, onChange }: Props) {
  const mark = fallback === undefined ? null : ((fallback - min) / (max - min)) * 100;
  return (
    <div className={s.row}>
      <span className={s.label}>{label}</span>
      <Radix.Root
        className={s.root}
        value={[value]}
        min={min}
        max={max}
        step={step}
        onValueChange={([v]) => onChange(v)}
        aria-label={label}
      >
        <Radix.Track className={s.track}>
          <Radix.Range className={s.range} />
          {mark !== null && <span className={s.mark} style={{ left: `${mark}%` }} />}
        </Radix.Track>
        <Radix.Thumb className={s.thumb} />
      </Radix.Root>
      <span className={s.value}>
        {show(value, step)}
        <small>{unit}</small>
      </span>
    </div>
  );
}
