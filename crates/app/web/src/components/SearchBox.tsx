import { Search, X } from "lucide-react";
import { useRef } from "react";
import { t } from "../i18n";
import s from "./SearchBox.module.css";

interface Props {
  value: string;
  placeholder: string;
  className?: string;
  autoFocus?: boolean;
  onChange(value: string): void;
}

export function SearchBox({ value, placeholder, className, autoFocus, onChange }: Props) {
  const ref = useRef<HTMLInputElement>(null);
  const clear = () => {
    onChange("");
    ref.current?.focus();
  };
  return (
    <label className={`${s.box} ${className ?? ""}`}>
      <Search />
      <input ref={ref} autoFocus={autoFocus} value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} />
      {value && (
        <button type="button" className={s.clear} aria-label={t("清空")} onClick={clear}>
          <X />
        </button>
      )}
    </label>
  );
}
