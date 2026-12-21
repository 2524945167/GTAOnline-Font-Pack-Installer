import * as Popover from "@radix-ui/react-popover";
import type { ComponentProps } from "react";
import { hex } from "./color";
import { ColorPicker } from "./ColorPicker";
import s from "./ColorButton.module.css";

/** Shows a color and opens the picker in a popover. */
export function ColorButton({ align = "end", ...picker }: ComponentProps<typeof ColorPicker> & { align?: "start" | "end" }) {
  return (
    <Popover.Root>
      <Popover.Trigger className={s.button}>
        <i style={{ background: hex(picker.value) }} />
        {hex(picker.value)}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content className={s.pop} side="bottom" align={align} sideOffset={6}>
          <ColorPicker {...picker} />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
