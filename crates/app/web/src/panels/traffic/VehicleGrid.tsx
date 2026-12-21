import { Check, ChevronRight } from "lucide-react";
import { type ReactNode, type RefObject, useMemo } from "react";
import { t, text } from "../../i18n";
import type { VehicleClass, VehicleEntry } from "./types";
import { useVehicleDrag } from "./useVehicleDrag";
import s from "./VehicleGrid.module.css";

interface Props<V extends VehicleEntry> {
  listRef: RefObject<HTMLDivElement | null>;
  classes: VehicleClass[];
  list: V[];
  classOf(v: V): string;
  /** Hides cards without changing the group totals. */
  visible?(v: V): boolean;
  /** Shows every group unfolded, for search results. */
  expanded: boolean;
  openGroups: Record<string, boolean>;
  onToggleGroup(id: string): void;
  selected: Set<string>;
  onApply(ids: string[], add: boolean): void;
  marked(v: V): boolean;
  note?(v: V): string;
  groupTag?(selectedCount: number): ReactNode;
  onMenu?(v: V): void;
  /** Shown when nothing matches. */
  empty?: string;
}

export function matchesQuery(v: VehicleEntry, q: string): boolean {
  if (!q) return true;
  const hay: unknown[] = [v.id, v.gameName ?? ""];
  for (const name of [v.name, v.make]) {
    if (name && typeof name === "object") hay.push(...Object.values(name));
    else if (typeof name === "string") hay.push(name);
  }
  return hay.some((item) => String(item ?? "").toLowerCase().includes(q));
}

/** Vehicle cards grouped by class; click, Shift-click or drag to check several. */
export function VehicleGrid<V extends VehicleEntry>(p: Props<V>) {
  const { preview, startDrag, handleCardClick } = useVehicleDrag(p.listRef, p.onApply);

  const duplicateNames = useMemo(() => {
    const counts = new Map<string, number>();
    for (const v of p.list) counts.set(text(v.name), (counts.get(text(v.name)) ?? 0) + 1);
    return counts;
  }, [p.list]);

  const groups = p.classes
    .map((cls) => {
      const all = p.list.filter((v) => p.classOf(v) === cls.id);
      return { cls, all, visible: p.visible ? all.filter(p.visible) : all };
    })
    .filter((g) => g.visible.length > 0);

  return (
    <div
      ref={p.listRef}
      className={`${s.list} ${preview?.mode === "add" ? s.dragAdd : ""} ${preview?.mode === "rem" ? s.dragRem : ""}`}
    >
      {groups.length === 0 && <p className={s.empty}>{p.empty ?? t("没有找到匹配的车")}</p>}
      {groups.map(({ cls, all, visible }) => {
        const isOpen = p.expanded || !!p.openGroups[cls.id];
        const groupCount = all.filter((v) => p.selected.has(v.id)).length;
        const ids = all.filter((v) => !v.missing).map((v) => v.id);
        return (
          <section key={cls.id} className={`${s.group} ${isOpen ? s.open : ""}`}>
            <div className={s.groupHead}>
              <button type="button" className={s.groupToggle} onClick={() => p.onToggleGroup(cls.id)}>
                <ChevronRight className={s.chev} />
                <span className={s.groupName}>{text(cls.name)}</span>
                <em className={s.groupCount}>
                  {groupCount} / {all.length}
                </em>
                {p.groupTag?.(groupCount)}
              </button>
              <button type="button" className={s.linkBtn} onClick={() => p.onApply(ids, true)}>
                {t("全选")}
              </button>
              <button type="button" className={s.linkBtn} onClick={() => p.onApply(ids, false)}>
                {t("清空")}
              </button>
            </div>

            {isOpen && (
              <div className={s.grid}>
                {visible.map((v) => {
                  const isOn = p.selected.has(v.id);
                  const label = text(v.name);
                  const sub = [text(v.make), (duplicateNames.get(label) ?? 0) > 1 || !label ? v.id : "", p.note?.(v)]
                    .filter(Boolean)
                    .join(" · ");
                  return (
                    <button
                      key={v.id}
                      type="button"
                      data-veh={v.id}
                      data-missing={v.missing ? "true" : undefined}
                      aria-pressed={isOn}
                      aria-disabled={v.missing || undefined}
                      data-tip={v.missing ? t("游戏里没有这个 DLC，安装时会跳过") : undefined}
                      className={`${s.card} ${isOn ? s.on : ""} ${v.missing ? s.missing : ""} ${p.marked(v) ? s.styled : ""} ${preview?.ids.has(v.id) ? s.dragging : ""}`}
                      onPointerDown={(e) => {
                        if (!v.missing) startDrag(v.id, isOn, e);
                      }}
                      onClick={(e) => {
                        if (!v.missing) handleCardClick(v.id, p.selected, e);
                      }}
                      onContextMenu={(e) => {
                        if (v.missing || !p.onMenu) return;
                        e.preventDefault();
                        p.onMenu(v);
                      }}
                    >
                      <span className={s.check} aria-hidden="true">
                        <Check />
                      </span>
                      <span className={s.carName}>{label || v.id}</span>
                      {sub && <small className={s.carSub}>{sub}</small>}
                    </button>
                  );
                })}
              </div>
            )}
          </section>
        );
      })}
    </div>
  );
}
