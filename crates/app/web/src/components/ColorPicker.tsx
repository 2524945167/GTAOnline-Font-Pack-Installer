import { RotateCcw } from "lucide-react";
import { type CSSProperties, type PointerEvent, useRef, useState } from "react";
import { t } from "../i18n";
import { Button } from "./Button";
import { hex, hsvToRgb, parseHex, PRESETS, rgbToHsv } from "./color";
import s from "./ColorPicker.module.css";

interface Props {
  value: number[];
  fallback: number[];
  alpha?: boolean;
  onChange(v: number[]): void;
}

/** Drags a pointer across `el` and reports the position as fractions of its box. */
function useDrag(onMove: (x: number, y: number) => void) {
  const ref = useRef<HTMLDivElement>(null);
  const at = (e: PointerEvent) => {
    const r = ref.current!.getBoundingClientRect();
    onMove(Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, (e.clientY - r.top) / r.height)));
  };
  return {
    ref,
    onPointerDown: (e: PointerEvent) => {
      ref.current!.setPointerCapture(e.pointerId);
      at(e);
    },
    onPointerMove: (e: PointerEvent) => e.buttons && at(e),
  };
}

function Channel({ name, value, max, unit, onChange }: { name: string; value: number; max: number; unit?: string; onChange(v: number): void }) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <label className={s.channel}>
      {name}
      <input
        value={draft ?? value}
        inputMode="numeric"
        maxLength={3}
        onChange={(e) => {
          const digits = e.target.value.replace(/\D/g, "");
          setDraft(digits);
          if (digits) onChange(Math.min(max, Number(digits)));
        }}
        onBlur={() => setDraft(null)}
      />
      {unit}
    </label>
  );
}

export function ColorPicker({ value, fallback, alpha, onChange }: Props) {
  const [hsv, setHsv] = useState(() => rgbToHsv(value));
  const [draft, setDraft] = useState<string | null>(null);
  const a = value[3] ?? 255;
  const put = (h: number, sat: number, v: number) => {
    setHsv([h, sat, v]);
    onChange([...hsvToRgb(h, sat, v), ...(alpha ? [a] : [])]);
  };
  const plane = useDrag((x, y) => put(hsv[0], x, 1 - y));
  const hue = useDrag((x) => put(x * 360, hsv[1], hsv[2]));
  const alphaBar = useDrag((x) => onChange([...value.slice(0, 3), Math.round(x * 255)]));
  const pick = (c: number[]) => {
    setHsv(rgbToHsv(c));
    onChange([...c.slice(0, 3), ...(alpha ? [a] : [])]);
  };
  const isDefault = hex(value) === hex(fallback) && a === (fallback[3] ?? 255);
  return (
    <div className={s.picker} style={{ "--h": hsv[0], "--c": hex(value) } as CSSProperties}>
      <div className={s.plane} {...plane}>
        <span className={s.knob} style={{ left: `${hsv[1] * 100}%`, top: `${(1 - hsv[2]) * 100}%` }} />
      </div>
      <div className={s.side}>
        <div className={s.hue} {...hue}>
          <span className={s.knob} style={{ left: `${hsv[0] / 3.6}%` }} />
        </div>
        {alpha && (
          <div className={s.alpha} {...alphaBar}>
            <span className={s.knob} style={{ left: `${a / 2.55}%` }} />
          </div>
        )}
        <div className={s.swatches}>
          {[["默认", fallback] as const, ...PRESETS].map(([name, c]) => (
            <button
              key={name}
              className={s.swatch}
              style={{ background: hex(c as number[]) }}
              aria-pressed={hex(c as number[]) === hex(value)}
              data-tip={`${t(name)} ${hex(c as number[])}`}
              aria-label={`${t(name)} ${hex(c as number[])}`}
              onClick={() => pick(c as number[])}
            />
          ))}
        </div>
        <div className={s.fields}>
          <label className={s.hexField}>
            #
            <input
              value={draft ?? hex(value).slice(1)}
              maxLength={7}
              onChange={(e) => {
                setDraft(e.target.value);
                const c = parseHex(e.target.value);
                if (c) pick(c);
              }}
              onBlur={() => setDraft(null)}
            />
          </label>
          {["R", "G", "B"].map((name, i) => (
            <Channel key={name} name={name} value={value[i]} max={255} onChange={(n) => pick(value.map((x, c) => (c === i ? n : x)))} />
          ))}
          {alpha && (
            <Channel name="A" value={Math.round(a / 2.55)} max={100} unit="%" onChange={(n) => onChange([...value.slice(0, 3), Math.round(n * 2.55)])} />
          )}
          <Button size="sm" variant="ghost" disabled={isDefault} onClick={() => pick(fallback)}>
            <RotateCcw />
            {t("恢复默认")}
          </Button>
        </div>
      </div>
    </div>
  );
}
