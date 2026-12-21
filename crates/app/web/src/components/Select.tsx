import * as Menu from "@radix-ui/react-dropdown-menu";
import { Check, ChevronDown } from "lucide-react";
import m from "./Menu.module.css";
import s from "./Select.module.css";

export interface Option {
  value: string;
  label: string;
  disabled?: boolean;
}

interface Props {
  id?: string;
  label?: string;
  value: string;
  options: Option[];
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  onChange(value: string): void;
}

/** Drop-down list; a native `select` opens the browser's own popup. */
export function Select({ id, label, value, options, placeholder, disabled, className, onChange }: Props) {
  const current = options.find((o) => o.value === value);
  return (
    <Menu.Root>
      <Menu.Trigger id={id} type="button" aria-label={label} disabled={disabled} className={`${s.trigger} ${className ?? ""}`}>
        <span className={current ? undefined : s.empty}>{current?.label ?? placeholder}</span>
        <ChevronDown />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Content className={`${m.menu} ${s.list}`} align="start" sideOffset={4} loop>
          <Menu.RadioGroup value={value} onValueChange={onChange}>
            {options.map((o) => (
              <Menu.RadioItem key={o.value} value={o.value} disabled={o.disabled} className={m.item}>
                <span className={s.check}>
                  <Menu.ItemIndicator>
                    <Check />
                  </Menu.ItemIndicator>
                </span>
                {o.label}
              </Menu.RadioItem>
            ))}
          </Menu.RadioGroup>
        </Menu.Content>
      </Menu.Portal>
    </Menu.Root>
  );
}
