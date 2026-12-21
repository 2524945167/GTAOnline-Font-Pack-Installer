import { rgba } from "../../components/color";
import { useStore } from "../../state/store";
import { HUD_ART } from "./art";
import s from "./HudPreview.module.css";

/** In-game look of one HUD colour; nothing is drawn for parameters without a reference. */
export function HudPreview({ paramId }: { paramId: string }) {
  const { model, params } = useStore();
  const art = HUD_ART[paramId];
  if (!art) return null;
  const colourOf = (id: string, fallback: string) => {
    const kit = model!.kits.find((k) => k.params?.some((p) => p.id === id));
    const value = kit && model!.sel.has(kit.id) ? params[id] : kit?.params!.find((p) => p.id === id)!.default;
    return value ? rgba(value as number[]) : fallback;
  };
  return (
    <div className={s.stage}>
      <svg viewBox={art.box.join(" ")} aria-hidden="true">
        {art.draw(colourOf(paramId, "#fff"), colourOf)}
      </svg>
    </div>
  );
}
