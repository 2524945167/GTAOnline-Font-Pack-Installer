import type { InputHTMLAttributes, ReactNode } from "react";
import s from "./Field.module.css";

type Props = InputHTMLAttributes<HTMLInputElement> & { label: ReactNode; hint?: ReactNode; mono?: boolean };

export function Field({ label, hint, mono, className, ...rest }: Props) {
  return (
    <label className={`${s.field} ${className ?? ""}`}>
      <span className={s.label}>{label}</span>
      <input className={`${s.input} ${mono ? s.mono : ""}`} {...rest} />
      {hint && <span className={s.hint}>{hint}</span>}
    </label>
  );
}

export function TextArea({ label, value, onChange, rows = 3 }: { label: ReactNode; value: string; onChange(v: string): void; rows?: number }) {
  return (
    <label className={s.field}>
      <span className={s.label}>{label}</span>
      <textarea className={s.input} rows={rows} value={value} onChange={(e) => onChange(e.target.value)} />
    </label>
  );
}
