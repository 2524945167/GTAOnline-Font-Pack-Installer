import { Plus } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import { Button } from "../../components/Button";
import { ColorPicker } from "../../components/ColorPicker";
import { Segmented } from "../../components/Segmented";
import { t, text } from "../../i18n";
import { useStore } from "../../state/store";
import { ColorPalette } from "./ColorPalette";
import {
  customColorUsers,
  customColorsOf,
  findParamByType,
  hexToRgb,
  newCustomColorId,
  rgbToHexLower,
  stylesOf,
  vehicleName,
} from "./helpers";
import { useTrafficStore } from "./store";
import type { CustomColor } from "./types";
import s from "./CustomColorsEditor.module.css";

export function CustomColorsEditor() {
  const st = useStore((x) => x.st);
  const params = useStore((x) => x.params);
  const setParam = useStore((x) => x.setParam);

  const catalog = useTrafficStore((x) => x.catalog);
  const appearance = useTrafficStore((x) => x.appearance);
  const pendingDeleteColorId = useTrafficStore((x) => x.pendingDeleteColorId);
  const pendingEditColorId = useTrafficStore((x) => x.pendingEditColorId);
  const loadCatalog = useTrafficStore((x) => x.loadCatalog);
  const loadAppearance = useTrafficStore((x) => x.loadAppearance);
  const clearPendingColor = useTrafficStore((x) => x.clearPendingColor);
  const deleteCustomColor = useTrafficStore((x) => x.deleteCustomColor);
  const replaceCustomColor = useTrafficStore((x) => x.replaceCustomColor);

  const [editingId, setEditingId] = useState<string | null>(pendingEditColorId);
  const [deletingId, setDeletingId] = useState<string | null>(pendingDeleteColorId);
  const [replacing, setReplacing] = useState(false);

  useEffect(() => {
    loadAppearance();
    loadCatalog();
  }, [loadAppearance, loadCatalog]);

  useEffect(() => {
    if (pendingEditColorId || pendingDeleteColorId) {
      if (pendingEditColorId) setEditingId(pendingEditColorId);
      if (pendingDeleteColorId) {
        setDeletingId(pendingDeleteColorId);
        setReplacing(false);
      }
      clearPendingColor();
    }
  }, [pendingEditColorId, pendingDeleteColorId, clearPendingColor]);

  const kits = st?.kits ?? [];
  const ccParam = findParamByType(kits, "vehicleColors");
  const styParam = findParamByType(kits, "vehicleStyles");
  const colors = customColorsOf(params, ccParam);
  const styles = stylesOf(params, styParam);
  const max = appearance?.custom?.max ?? 32;
  const types = appearance?.types ?? [];
  const typeOptions = types.map((tp) => ({ id: tp.id, label: text(tp.name) }));

  const putColors = (next: CustomColor[]) => {
    if (ccParam) setParam(ccParam.id, next);
  };

  const addColor = () => {
    const id = newCustomColorId();
    const typeId = types[0]?.id ?? "normal";
    putColors([...colors, { id, rgb: "#ffffff", type: typeId }]);
    setEditingId(id);
    setDeletingId(null);
    setReplacing(false);
  };

  const updateColorRgb = (id: string, rgb: number[]) => {
    const h = rgbToHexLower(rgb);
    putColors(colors.map((c) => (c.id === id ? { ...c, rgb: h } : c)));
  };

  const updateColorType = (id: string, typeId: string) => {
    putColors(colors.map((c) => (c.id === id ? { ...c, type: typeId } : c)));
  };

  return (
    <div className={s.wrap}>
      <p className={s.hint}>{t("自定义颜色会出现在外观选色板的「自定义」组")}</p>

      {colors.length === 0 && <p className={s.empty}>{t("还没有自定义颜色")}</p>}

      <div className={s.list}>
        {colors.map((c) => {
          const users = customColorUsers(c.id, styles);
          const isEditing = editingId === c.id;
          const isDeleting = deletingId === c.id;
          return (
            <div key={c.id} className={s.item}>
              <div className={`${s.row} ${isEditing ? s.rowActive : ""}`}>
                <button
                  type="button"
                  className={s.swatchBtn}
                  style={{ "--c": c.rgb } as CSSProperties}
                  onClick={() => setEditingId(isEditing ? null : c.id)}
                >
                  <span className={s.chip} aria-hidden="true" />
                  <span className={s.usage}>{users.length ? `${users.length} ${t("辆")}` : t("未使用")}</span>
                  <small className={s.hex}>{c.rgb.toUpperCase()}</small>
                </button>

                <div className={s.types}>
                  <Segmented
                    label={c.rgb.toUpperCase()}
                    value={c.type}
                    options={typeOptions}
                    onChange={(tp) => updateColorType(c.id, tp)}
                  />
                </div>

                <button
                  type="button"
                  className={s.delBtn}
                  onClick={() => {
                    setReplacing(false);
                    setDeletingId(isDeleting ? null : c.id);
                  }}
                >
                  {t("删除")}
                </button>
              </div>

              {isEditing && (
                <div className={s.editor}>
                  <ColorPicker
                    key={c.id}
                    value={hexToRgb(c.rgb)}
                    fallback={[255, 255, 255]}
                    onChange={(rgb) => updateColorRgb(c.id, rgb)}
                  />
                </div>
              )}

              {isDeleting && (
                <div className={s.deleteBox}>
                  {users.length > 0 ? (
                    <>
                      <p className={s.delTitle}>{t("这些车正在使用这个颜色：")}</p>
                      <div className={s.users}>{users.map((m) => vehicleName(m, catalog)).join("、")}</div>
                      <small className={s.delDesc}>
                        {t("删除后，基于原版修改的颜色组会还原为原版颜色，新添加的颜色组会被移除。")}
                      </small>
                      <div className={s.delActions}>
                        <Button
                          size="sm"
                          onClick={() => {
                            setDeletingId(null);
                            setReplacing(false);
                          }}
                        >
                          {t("取消删除")}
                        </Button>
                        <Button size="sm" onClick={() => setReplacing((r) => !r)}>
                          {t("替换成另一个颜色")}
                        </Button>
                        <Button
                          size="sm"
                          variant="danger"
                          onClick={() => {
                            if (deleteCustomColor(c.id)) {
                              setDeletingId(null);
                              setReplacing(false);
                              if (editingId === c.id) setEditingId(null);
                            }
                          }}
                        >
                          {t("确认删除")}
                        </Button>
                      </div>
                      {replacing && appearance && (
                        <div className={s.replaceWrap}>
                          <small className={s.delDesc}>{t("选择替换用的颜色，替换后删除")}</small>
                          <ColorPalette
                            appearance={appearance}
                            customColors={colors}
                            current={null}
                            skipCustomId={c.id}
                            onSelect={(slot) => {
                              replaceCustomColor(c.id, slot);
                              setDeletingId(null);
                              setReplacing(false);
                              if (editingId === c.id) setEditingId(null);
                            }}
                          />
                        </div>
                      )}
                    </>
                  ) : (
                    <>
                      <p className={s.delTitle}>{t("确定要删除这个自定义颜色吗？")}</p>
                      <div className={s.delActions}>
                        <Button
                          size="sm"
                          onClick={() => {
                            setDeletingId(null);
                            setReplacing(false);
                          }}
                        >
                          {t("取消删除")}
                        </Button>
                        <Button
                          size="sm"
                          variant="danger"
                          onClick={() => {
                            if (deleteCustomColor(c.id)) {
                              setDeletingId(null);
                              if (editingId === c.id) setEditingId(null);
                            }
                          }}
                        >
                          {t("确认删除")}
                        </Button>
                      </div>
                    </>
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>

      <div>
        <Button size="sm" disabled={colors.length >= max} onClick={addColor}>
          <Plus />
          {t("添加颜色")}
        </Button>
      </div>
    </div>
  );
}
