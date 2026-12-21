import { Check, Plus, RotateCcw } from "lucide-react";
import { type CSSProperties, useEffect, useMemo, useState } from "react";
import { Button } from "../../components/Button";
import { currentLang, t, text } from "../../i18n";
import { useStore } from "../../state/store";
import { ColorPalette } from "./ColorPalette";
import {
  COLOR_SLOTS,
  cleanStyle,
  customColorUsers,
  customColorsOf,
  describeColor,
  effectiveStyle,
  findBadStyleCars,
  findParamByType,
  findVehicleParams,
  stylesOf,
} from "./helpers";
import { useTrafficStore } from "./store";
import type { ColorSet, ColorSlot, StyleMap, VehicleStyle } from "./types";
import s from "./AppearanceEditor.module.css";

const LIVERY_FALLBACK: Record<string, string> = { zh_CN: "涂装", en: "Livery", jp: "ペイント", ko: "상징" };

export function AppearanceEditor({ vehicleId }: { vehicleId: string }) {
  const st = useStore((x) => x.st);
  const params = useStore((x) => x.params);
  const setParam = useStore((x) => x.setParam);

  const appearance = useTrafficStore((x) => x.appearance);
  const loadAppearance = useTrafficStore((x) => x.loadAppearance);
  const openColors = useTrafficStore((x) => x.openColors);
  const deleteCustomColor = useTrafficStore((x) => x.deleteCustomColor);

  const [activeSlot, setActiveSlot] = useState<[number, number] | null>(null);

  useEffect(() => {
    loadAppearance();
  }, [loadAppearance]);

  useEffect(() => {
    setActiveSlot(null);
  }, [vehicleId]);

  const kits = st?.kits ?? [];
  const styParam = findParamByType(kits, "vehicleStyles");
  const ccParam = findParamByType(kits, "vehicleColors");
  const styles = stylesOf(params, styParam);
  const customColors = customColorsOf(params, ccParam);

  const isSelected = useMemo(() => {
    const union = new Set(
      findVehicleParams(kits).flatMap((p) => {
        const val = params[p.id];
        return Array.isArray(val) ? (val as string[]) : [];
      }),
    );
    return union.has(vehicleId);
  }, [kits, params, vehicleId]);

  if (!appearance) {
    return <p className={s.notice}>{t("正在读取外观数据…")}</p>;
  }

  const base = appearance.vehicles[vehicleId];
  if (!base?.styleable) {
    return <p className={s.notice}>{t("这辆车不能改外观")}</p>;
  }

  const eff = effectiveStyle(vehicleId, styles, appearance);
  const modified = !!styles[vehicleId];
  const hasBadColor = findBadStyleCars(styles, customColors, appearance).includes(vehicleId);

  const putStyle = (patch: Partial<VehicleStyle> | null) => {
    if (!styParam) return;
    const nextAll: StyleMap = { ...styles };
    const cleaned = patch ? cleanStyle(vehicleId, { ...nextAll[vehicleId], ...patch }, appearance) : null;
    if (cleaned) nextAll[vehicleId] = cleaned;
    else delete nextAll[vehicleId];
    setParam(styParam.id, nextAll);
  };

  const editColors = (fn: (groups: ColorSet[]) => void) => {
    const groups = eff.colors.slice(0, 32).map((g) => [...g] as ColorSet);
    fn(groups);
    putStyle({ colors: groups });
  };

  const togglePlate = (plateId: number) => {
    const next = eff.plates.includes(plateId)
      ? eff.plates.filter((id) => id !== plateId)
      : [...eff.plates, plateId].sort((a, b) => a - b);
    if (next.length) putStyle({ plates: next });
  };

  const handleSelectColor = (slot: ColorSlot, spec?: number) => {
    if (!activeSlot) return;
    const [gi, si] = activeSlot;
    editColors((groups) => {
      if (!groups[gi]) return;
      groups[gi][si] = slot;
      if (si === 0 && spec != null) groups[gi][2] = spec;
    });
  };

  const handleRemoveCustom = (id: string) => {
    if (customColorUsers(id, styles).length === 0) {
      deleteCustomColor(id);
    } else {
      openColors({ deleteId: id });
    }
  };

  const liveryCount = base.liveries ?? 0;
  const lang = currentLang();

  return (
    <div className={s.wrap}>
      {!isSelected && <p className={s.warn}>{t("这辆车没有选中，外观不会生效")}</p>}
      {hasBadColor && <p className={s.bad}>{t("这辆车有无效的颜色，请重新选择或删除那一组")}</p>}

      <div className={s.secHead}>
        <div>
          <h4>{t("颜色组")}</h4>
          <small>{t("刷车时随机挑一组")}</small>
        </div>
        <Button
          size="sm"
          disabled={!modified}
          onClick={() => {
            setActiveSlot(null);
            putStyle(null);
          }}
        >
          <RotateCcw />
          {t("恢复原版")}
        </Button>
      </div>

      <div className={s.colorGroups}>
        {eff.colors.map((group, gi) => {
          const isOpenGroup = activeSlot?.[0] === gi;
          const activeColIdx = isOpenGroup ? activeSlot[1] : -1;
          return (
            <div key={gi} className={s.groupBlock}>
              <div className={s.colorRow}>
                {group.map((slot, si) => {
                  const info = describeColor(slot, customColors, appearance);
                  const isActive = isOpenGroup && activeColIdx === si;
                  return (
                    <button
                      key={si}
                      type="button"
                      className={`${s.slotBtn} ${isActive ? s.slotActive : ""} ${info.bad ? s.slotBad : ""}`}
                      style={{ "--c": info.css } as CSSProperties}
                      onClick={() => setActiveSlot(isActive ? null : [gi, si])}
                    >
                      <span className={s.chip} aria-hidden="true" />
                      <span className={s.slotName}>{t(COLOR_SLOTS[si])}</span>
                      <small className={s.slotVal}>
                        {info.label}
                        {info.indexTag && <em className={s.idx}> {info.indexTag}</em>}
                      </small>
                    </button>
                  );
                })}
                <button
                  type="button"
                  className={s.delBtn}
                  disabled={eff.colors.length <= 1}
                  onClick={() => {
                    setActiveSlot(null);
                    editColors((groups) => groups.splice(gi, 1));
                  }}
                >
                  {t("删除")}
                </button>
              </div>
              {isOpenGroup && (
                <ColorPalette
                  appearance={appearance}
                  customColors={customColors}
                  current={group[activeColIdx] ?? null}
                  onSelect={handleSelectColor}
                  onAddCustom={() => openColors({ addNew: true })}
                  onManageCustom={() => openColors()}
                  onRemoveCustom={handleRemoveCustom}
                />
              )}
            </div>
          );
        })}
      </div>

      <div>
        <Button
          size="sm"
          disabled={eff.colors.length >= 32}
          onClick={() => editColors((groups) => groups.push([...(groups.at(-1) ?? [0, 0, 0, 0])] as ColorSet))}
        >
          <Plus />
          {t("添加颜色组")}
        </Button>
      </div>

      {liveryCount > 0 && (
        <section className={s.section}>
          <h4>{t("原厂涂装")}</h4>
          <small>
            {t("这辆车有")} {liveryCount} {t("套涂装，在车流里随机出现")}
          </small>
          <div className={s.liveries}>
            {[...Array(liveryCount).keys()].map((i) => {
              const localized = base.liveryNames?.[i];
              const name = localized ? text(localized) : `${LIVERY_FALLBACK[lang] ?? "涂装"} ${i + 1}`;
              return (
                <span key={i} className={s.liveryTag}>
                  {name}
                </span>
              );
            })}
          </div>
        </section>
      )}

      <section className={s.section}>
        <h4>{t("车牌样式")}</h4>
        <div className={s.plateGrid}>
          {appearance.plates.map((plate) => {
            const isOn = eff.plates.includes(plate.id);
            return (
              <button
                key={plate.id}
                type="button"
                className={`${s.plateCard} ${isOn ? s.plateOn : ""}`}
                aria-pressed={isOn}
                onClick={() => togglePlate(plate.id)}
              >
                <span className={s.plateCheck} aria-hidden="true">
                  <Check />
                </span>
                <span className={s.plateName}>{text(plate.name)}</span>
              </button>
            );
          })}
        </div>
      </section>
    </div>
  );
}
