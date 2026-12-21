import { ChevronDown } from "lucide-react";
import { useState } from "react";
import { Chips } from "../components/Chips";
import { ColorButton } from "../components/ColorButton";
import type { Param } from "../api/types";
import { Slider } from "../components/Slider";
import { Switch } from "../components/Switch";
import { t } from "../i18n";
import { isColor } from "../model/diff";
import { useStore } from "../state/store";
import { HandlingParam } from "../panels/handling/HandlingParam";
import { VehicleParam } from "../panels/traffic/VehicleParam";
import s from "./ParamPanel.module.css";

function ColorLine({ p }: { p: Param }) {
  const value = (useStore((x) => x.params[p.id]) as number[]) ?? (p.default as number[]);
  const setParam = useStore((x) => x.setParam);
  return (
    <div className={s.color}>
      <span>{p.label}</span>
      <ColorButton value={value} fallback={p.default as number[]} alpha={p.alpha} onChange={(v) => setParam(p.id, v)} />
    </div>
  );
}

/** Tick boxes; the last one stays ticked, since the kit needs at least one. */
function ChoicesLine({ p }: { p: Param }) {
  const picked = (useStore((x) => x.params[p.id]) as string[]) ?? (p.default as string[]);
  const setParam = useStore((x) => x.setParam);
  const ids = p.options!.map((o) => o.id);
  const toggle = (id: string, on: boolean) => {
    const next = ids.filter((x) => (x === id ? on : picked.includes(x)));
    if (next.length) setParam(p.id, next);
  };
  return (
    <div className={s.choices}>
      <span>{p.label}</span>
      <Chips
        items={p.options!.map((o) => ({
          ...o,
          checked: picked.includes(o.id),
        }))}
        onToggle={toggle}
      />
    </div>
  );
}

function ParamLine({ p, colors }: { p: Param; colors: boolean }) {
  const value = useStore((x) => x.params[p.id]);
  const setParam = useStore((x) => x.setParam);
  if (p.type === "vehicles") return <VehicleParam param={p} />;
  if (p.type === "vehicleHandling" || p.type === "weaponStats" || p.type === "ammoStats") return <HandlingParam param={p} kind={p.type} />;
  if (p.type === "vehicleStyles" || p.type === "vehicleColors") return null;
  if (p.type === "choices") return <ChoicesLine p={p} />;
  if (isColor(p)) return colors ? <ColorLine p={p} /> : null;
  if (p.type === "switch")
    return (
      <label className={s.switch}>
        <span>{p.label}</span>
        <Switch checked={Number(value) === 1} onChange={(on) => setParam(p.id, on ? 1 : 0)} label={p.label} />
      </label>
    );
  return (
    <Slider
      label={p.label}
      value={Number(value ?? p.default)}
      min={p.min ?? 0}
      max={p.max ?? 1}
      step={p.step ?? 0.1}
      unit={p.unit}
      fallback={Number(p.default)}
      onChange={(v) => setParam(p.id, v)}
    />
  );
}

/** Number, switch and vehicle parameters of one kit (colours too with `colors`); advanced ones fold away. */
export function ParamPanel({ kitId, colors = false }: { kitId: string; colors?: boolean }) {
  const kit = useStore((x) => x.model?.kit(kitId));
  const [more, setMore] = useState(false);
  const params = (kit?.params ?? []).filter((p) => p.type !== "vehicleStyles" && p.type !== "vehicleColors" && (colors || !isColor(p)));
  if (!params.length) return null;
  const basic = params.filter((p) => !p.advanced);
  const advanced = params.filter((p) => p.advanced);
  return (
    <div className={s.panel}>
      {basic.map((p) => (
        <ParamLine key={p.id} p={p} colors={colors} />
      ))}
      {more && advanced.map((p) => <ParamLine key={p.id} p={p} colors={colors} />)}
      {advanced.length > 0 && (
        <button className={s.more} aria-expanded={more} onClick={() => setMore(!more)}>
          {t("更多参数")}
          <ChevronDown />
        </button>
      )}
    </div>
  );
}
