import { useState } from "react";
import type { Item } from "../api/types";
import { ColorPicker } from "../components/ColorPicker";
import { hex } from "../components/color";
import { Switch } from "../components/Switch";
import { t, text } from "../i18n";
import { HudPreview } from "../panels/hud/HudPreview";
import { useStore } from "../state/store";
import s from "./ColorsItem.module.css";

/** HUD colour tiles: each child switches one kit whose colour parameter is edited below the grid. */
export function ColorsItem({ it }: { it: Item }) {
  const { model, params, edit, setParam } = useStore();
  const [open, setOpen] = useState<string | null>(null);
  const m = model!;
  const tiles = it.children!.filter((c) => m.present(c.kits) && c.param);
  const paramOf = (kitId: string, id: string) => m.kit(kitId)?.params?.find((p) => p.id === id);
  const current = tiles.find((c) => c.id === open && c.kits.some((k) => m.sel.has(k)));
  const def = current && paramOf(current.kits[0], current.param!);
  return (
    <section className={s.section}>
      <h2 className={s.title}>{text(it.name)}</h2>
      <div className={s.grid}>
        {tiles.map((c) => {
          const on = c.kits.some((k) => m.sel.has(k));
          const v = (params[c.param!] as number[]) ?? [255, 255, 255];
          return (
            <div key={c.id} className={`${s.tile} ${on ? s.on : ""} ${c.id === open && on ? s.open : ""}`} data-tip={text(c.tip)}>
              <button
                className={s.hit}
                onClick={() => {
                  if (!on) edit((x) => x.flipChild(c.id, true));
                  setOpen(on && open === c.id ? null : c.id);
                }}
              >
                <span className={s.swatch} style={{ background: on ? hex(v) : "transparent" }} />
                <span className={s.name}>{text(c.name)}</span>
                <span className={s.value}>{on ? hex(v) : t("原版")}</span>
              </button>
              <Switch checked={on} onChange={(v2) => edit((x) => x.flipChild(c.id, v2))} label={text(c.name)} />
            </div>
          );
        })}
      </div>
      {current && def && (
        <div className={s.editor}>
          <HudPreview paramId={def.id} />
          <ColorPicker
            key={current.id}
            value={(params[def.id] as number[]) ?? (def.default as number[])}
            fallback={def.default as number[]}
            alpha={def.alpha}
            onChange={(v) => setParam(def.id, v)}
          />
        </div>
      )}
    </section>
  );
}
