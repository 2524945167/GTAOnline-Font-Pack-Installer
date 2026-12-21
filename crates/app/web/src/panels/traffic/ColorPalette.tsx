import { Plus, X } from "lucide-react";
import { type CSSProperties, useCallback, useState } from "react";
import { ContextMenu } from "../../components/ContextMenu";
import { t, text } from "../../i18n";
import { groupLabel, paletteCss, paletteGroups, resolvePaletteRow } from "./helpers";
import type { ColorSlot, CustomColor, VehicleAppearance } from "./types";
import s from "./ColorPalette.module.css";

interface Props {
  appearance: VehicleAppearance;
  customColors: CustomColor[];
  current: ColorSlot | null;
  skipCustomId?: string;
  onSelect: (slot: ColorSlot, spec?: number) => void;
  onAddCustom?: () => void;
  onManageCustom?: () => void;
  onRemoveCustom?: (id: string) => void;
}

interface ContextMenuState {
  id: string;
  x: number;
  y: number;
}

export function ColorPalette({
  appearance,
  customColors,
  current,
  skipCustomId,
  onSelect,
  onAddCustom,
  onManageCustom,
  onRemoveCustom,
}: Props) {
  const [ctx, setCtx] = useState<ContextMenuState | null>(null);
  const closeMenu = useCallback(() => setCtx(null), []);

  const groups = paletteGroups(appearance);
  const highlightGroup = typeof current === "number" ? resolvePaletteRow(current, appearance)?.g : null;
  let matchedPalette = false;

  const visibleCustom = customColors.filter((c) => c.id !== skipCustomId);
  const maxCustom = appearance.custom?.max ?? 32;
  const canAddCustom = !skipCustomId && !!onAddCustom && visibleCustom.length < maxCustom;
  const showCustomSection = visibleCustom.length > 0 || canAddCustom;

  return (
    <div className={s.palette}>
      {groups.map((group) => {
        const items = group.items.filter((it) => appearance.palette[it.i]);
        if (!items.length) return null;
        return (
          <div key={group.id} className={s.section}>
            <div className={s.head}>
              <span>{groupLabel(group.name)}</span>
            </div>
            <div className={s.swatches}>
              {items.map((it, idx) => {
                const entry = appearance.palette[it.i];
                const isSelected = !matchedPalette && group.id === highlightGroup && it.i === current;
                if (isSelected) matchedPalette = true;
                const css = paletteCss(entry);
                const label = it.name ? text(it.name) : t("稀有色");
                const isRare = group.id === "rare";
                return (
                  <button
                    key={`${group.id}-${it.i}-${idx}`}
                    type="button"
                    className={`${s.swatch} ${isSelected ? s.on : ""} ${isRare ? s.rare : ""}`}
                    style={{ "--c": css } as CSSProperties}
                    data-tip={`${label} #${it.i}`}
                    aria-label={`${label} #${it.i}`}
                    aria-pressed={isSelected}
                    onClick={() => onSelect(it.i, it.spec)}
                  >
                    {isRare && <span className={s.rareIdx}>{it.i}</span>}
                  </button>
                );
              })}
            </div>
          </div>
        );
      })}

      {showCustomSection && (
        <div className={s.section}>
          <div className={s.head}>
            <span>{t("自定义")}</span>
            {!skipCustomId && visibleCustom.length > 0 && onManageCustom && (
              <button type="button" className={s.linkBtn} onClick={onManageCustom}>
                {t("管理")}
              </button>
            )}
          </div>
          <div className={s.swatches}>
            {visibleCustom.map((c) => {
              const isSelected = current === c.id;
              const label = `${t("自定义")} ${c.rgb.toUpperCase()}`;
              return (
                <button
                  key={c.id}
                  type="button"
                  className={`${s.swatch} ${isSelected ? s.on : ""}`}
                  style={{ "--c": c.rgb } as CSSProperties}
                  data-tip={label}
                  aria-label={label}
                  aria-pressed={isSelected}
                  onClick={() => onSelect(c.id)}
                  onContextMenu={(e) => {
                    if (skipCustomId || !onRemoveCustom) return;
                    e.preventDefault();
                    setCtx({ id: c.id, x: e.clientX, y: e.clientY });
                  }}
                />
              );
            })}
            {canAddCustom && (
              <button
                type="button"
                className={`${s.swatch} ${s.addBtn}`}
                data-tip={t("添加颜色")}
                aria-label={t("添加颜色")}
                onClick={onAddCustom}
              >
                <Plus />
              </button>
            )}
          </div>
        </div>
      )}

      {ctx && onRemoveCustom && (
        <ContextMenu
          x={ctx.x}
          y={ctx.y}
          items={[{ label: t("删除颜色"), icon: <X />, danger: true, run: () => onRemoveCustom(ctx.id) }]}
          onClose={closeMenu}
        />
      )}
    </div>
  );
}
