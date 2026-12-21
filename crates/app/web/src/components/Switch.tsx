import * as Radix from "@radix-ui/react-switch";
import s from "./Switch.module.css";

interface Props {
  checked: boolean;
  onChange(on: boolean): void;
  disabled?: boolean;
  label?: string;
}

export function Switch({ checked, onChange, disabled, label }: Props) {
  return (
    <Radix.Root className={s.root} checked={checked} onCheckedChange={onChange} disabled={disabled} aria-label={label}>
      <Radix.Thumb className={s.thumb} />
    </Radix.Root>
  );
}
