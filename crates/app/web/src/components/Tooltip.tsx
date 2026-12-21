import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import s from "./Tooltip.module.css";

const DELAY = 500;
const GAP = 6;

/** Shows the `data-tip` text of whatever the pointer rests on; used in place of the native `title`. */
export function Tooltip() {
  const [tip, setTip] = useState<{ text: string; box: DOMRect } | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let timer = 0;
    let current: Element | null = null;
    const hide = () => {
      clearTimeout(timer);
      setTip(null);
    };
    const over = (e: PointerEvent) => {
      const next = (e.target as Element).closest("[data-tip]");
      if (next === current) return;
      hide();
      current = next;
      const text = next?.getAttribute("data-tip");
      if (text) timer = setTimeout(() => setTip({ text, box: next!.getBoundingClientRect() }), DELAY);
    };
    const leave = () => {
      hide();
      current = null;
    };
    const closers = ["pointerdown", "keydown", "scroll", "blur"];
    addEventListener("pointerover", over);
    document.documentElement.addEventListener("pointerleave", leave);
    for (const name of closers) addEventListener(name, hide, true);
    return () => {
      hide();
      removeEventListener("pointerover", over);
      document.documentElement.removeEventListener("pointerleave", leave);
      for (const name of closers) removeEventListener(name, hide, true);
    };
  }, []);
  useLayoutEffect(() => {
    if (!tip) return;
    const { style, offsetWidth, offsetHeight } = ref.current!;
    const { box } = tip;
    const below = box.bottom + GAP + offsetHeight < innerHeight;
    style.left = `${Math.max(8, Math.min(box.left + (box.width - offsetWidth) / 2, innerWidth - offsetWidth - 8))}px`;
    style.top = `${below ? box.bottom + GAP : box.top - GAP - offsetHeight}px`;
  }, [tip]);
  return (
    tip &&
    createPortal(
      <div ref={ref} role="tooltip" className={s.tip}>
        {tip.text}
      </div>,
      document.body,
    )
  );
}
