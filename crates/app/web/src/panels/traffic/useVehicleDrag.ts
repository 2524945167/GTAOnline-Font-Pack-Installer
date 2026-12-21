import { type RefObject, useCallback, useEffect, useRef, useState } from "react";

export interface DragPreview {
  mode: "add" | "rem";
  ids: Set<string>;
}

interface DragState {
  a: string;
  b: string;
  add: boolean;
  x: number;
  y: number;
  moved: boolean;
}

function cardElements(listEl: HTMLElement | null): HTMLElement[] {
  return listEl ? [...listEl.querySelectorAll<HTMLElement>("[data-veh]")] : [];
}

function rangeIds(listEl: HTMLElement | null, a: string, b: string): string[] {
  const cards = cardElements(listEl);
  const i = cards.findIndex((el) => el.dataset.veh === a);
  const j = cards.findIndex((el) => el.dataset.veh === b);
  if (i < 0 || j < 0) return [];
  return cards
    .slice(Math.min(i, j), Math.max(i, j) + 1)
    .filter((el) => el.dataset.missing !== "true")
    .map((el) => el.dataset.veh!);
}

function cardAtPoint(listEl: HTMLElement | null, x: number, y: number): string | null {
  if (!listEl) return null;
  const r = listEl.getBoundingClientRect();
  const cx = Math.min(Math.max(x, r.left + 8), r.right - 8);
  const cy = Math.min(Math.max(y, r.top + 6), r.bottom - 6);
  const direct = document.elementFromPoint(cx, cy)?.closest?.<HTMLElement>("[data-veh]");
  if (direct && listEl.contains(direct)) return direct.dataset.veh ?? null;

  let best: string | null = null;
  let bestDist = Infinity;
  for (const el of cardElements(listEl)) {
    const q = el.getBoundingClientRect();
    if (q.bottom < r.top || q.top > r.bottom) continue;
    const dx = Math.max(q.left - cx, 0, cx - q.right);
    const dy = Math.max(q.top - cy, 0, cy - q.bottom);
    const d = dy * 4 + dx;
    if (d < bestDist) {
      bestDist = d;
      best = el.dataset.veh ?? null;
    }
  }
  return best;
}

export function useVehicleDrag(
  listRef: RefObject<HTMLDivElement | null>,
  onApply: (ids: string[], add: boolean) => void,
) {
  const [preview, setPreview] = useState<DragPreview | null>(null);
  const dragRef = useRef<DragState | null>(null);
  const lastIdRef = useRef<string | null>(null);
  const skipClickRef = useRef(false);
  const rafRef = useRef(0);
  const applyRef = useRef(onApply);
  applyRef.current = onApply;

  const paint = useCallback(() => {
    const d = dragRef.current;
    if (!d?.moved) {
      setPreview(null);
      return;
    }
    setPreview({
      mode: d.add ? "add" : "rem",
      ids: new Set(rangeIds(listRef.current, d.a, d.b)),
    });
  }, [listRef]);

  useEffect(() => {
    const tickScroll = () => {
      const d = dragRef.current;
      if (!d?.moved) {
        rafRef.current = 0;
        return;
      }
      const el = listRef.current;
      if (el) {
        const r = el.getBoundingClientRect();
        const delta = d.y < r.top + 36 ? d.y - r.top - 36 : d.y > r.bottom - 36 ? d.y - r.bottom + 36 : 0;
        if (delta) {
          el.scrollTop += Math.max(-24, Math.min(24, delta / 2));
          const hit = cardAtPoint(el, d.x, d.y);
          if (hit && hit !== d.b) {
            d.b = hit;
            paint();
          }
        }
      }
      rafRef.current = requestAnimationFrame(tickScroll);
    };

    const onMove = (e: PointerEvent) => {
      const d = dragRef.current;
      if (!d) return;
      d.x = e.clientX;
      d.y = e.clientY;
      const hit = cardAtPoint(listRef.current, e.clientX, e.clientY);
      if (!d.moved) {
        if (!hit || hit === d.a) return;
        d.moved = true;
        if (!rafRef.current) rafRef.current = requestAnimationFrame(tickScroll);
      }
      if (hit) d.b = hit;
      paint();
    };

    const onEnd = (e: PointerEvent) => {
      const d = dragRef.current;
      if (!d) return;
      dragRef.current = null;
      if (rafRef.current) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = 0;
      }
      setPreview(null);
      if (!d.moved || e.type === "pointercancel") return;
      // Suppress the synthetic click event fired right after pointerup.
      skipClickRef.current = true;
      setTimeout(() => {
        skipClickRef.current = false;
      }, 0);
      lastIdRef.current = d.b;
      applyRef.current(rangeIds(listRef.current, d.a, d.b), d.add);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onEnd);
    window.addEventListener("pointercancel", onEnd);
    return () => {
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onEnd);
      window.removeEventListener("pointercancel", onEnd);
    };
  }, [listRef, paint]);

  const startDrag = useCallback((id: string, currentlySelected: boolean, e: React.PointerEvent) => {
    if (e.button !== 0 || e.shiftKey) return;
    dragRef.current = { a: id, b: id, add: !currentlySelected, x: e.clientX, y: e.clientY, moved: false };
  }, []);

  const handleCardClick = useCallback(
    (id: string, selectedSet: Set<string>, e: React.MouseEvent) => {
      if (skipClickRef.current) return;
      if (e.shiftKey && lastIdRef.current && lastIdRef.current !== id) {
        applyRef.current(rangeIds(listRef.current, lastIdRef.current, id), selectedSet.has(lastIdRef.current));
      } else {
        applyRef.current([id], !selectedSet.has(id));
      }
      lastIdRef.current = id;
    },
    [listRef],
  );

  return { preview, startDrag, handleCardClick };
}
