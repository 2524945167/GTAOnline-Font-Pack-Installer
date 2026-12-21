import { Plus, X } from "lucide-react";
import type { StudioParam } from "../../api/studio";
import { Button } from "../../components/Button";
import { Select } from "../../components/Select";
import { t } from "../../i18n";
import { useStudio } from "../../state/studio";
import s from "./ParamsTab.module.css";

const DEFAULTS: Record<StudioParam["type"], Partial<StudioParam>> = {
  number: { default: 1, min: 0, max: 2, step: 0.1 },
  switch: { default: 1 },
  color: { default: [255, 255, 255] },
};

function num(v: string) {
  const n = Number(v);
  return v.trim() === "" || Number.isNaN(n) ? undefined : n;
}

export function ParamsTab() {
  const { draft, change } = useStudio();
  const params = draft!.params ?? [];
  const put = (next: StudioParam[]) => change((k) => ({ ...k, params: next }));
  const edit = (i: number, patch: Partial<StudioParam>) => put(params.map((p, n) => (n === i ? { ...p, ...patch } : p)));
  return (
    <div className={s.tab}>
      <p className={s.hint}>{t("参数会出现在组件的开关下面，玩家安装前可以调。在操作的配置里写 {{参数ID}} 引用它的值")}</p>
      {params.length > 0 && (
        <table className={s.table}>
          <thead>
            <tr>
              <th>ID</th>
              <th>{t("名称")}</th>
              <th>{t("类型")}</th>
              <th>{t("默认值")}</th>
              <th>{t("最小")}</th>
              <th>{t("最大")}</th>
              <th>{t("步长")}</th>
              <th>{t("单位")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {params.map((p, i) => (
              <tr key={i}>
                <td>
                  <input className={s.mono} value={p.id} onChange={(e) => edit(i, { id: e.target.value })} />
                </td>
                <td>
                  <input value={typeof p.label === "string" ? p.label : (p.label.zh_CN ?? "")} onChange={(e) => edit(i, { label: e.target.value })} />
                </td>
                <td>
                  <Select
                    label={t("类型")}
                    value={p.type}
                    options={[
                      { value: "number", label: t("数值") },
                      { value: "switch", label: t("开关") },
                      { value: "color", label: t("颜色") },
                    ]}
                    onChange={(type) => edit(i, { type: type as StudioParam["type"], ...DEFAULTS[type as StudioParam["type"]] })}
                  />
                </td>
                <td>
                  <input
                    className={s.mono}
                    value={Array.isArray(p.default) ? p.default.join(",") : String(p.default ?? "")}
                    onChange={(e) =>
                      edit(i, { default: p.type === "color" ? e.target.value.split(",").map((x) => Number(x) || 0) : (num(e.target.value) ?? 0) })
                    }
                  />
                </td>
                {(["min", "max", "step"] as const).map((f) => (
                  <td key={f}>
                    <input className={s.mono} disabled={p.type !== "number"} value={p[f] ?? ""} onChange={(e) => edit(i, { [f]: num(e.target.value) })} />
                  </td>
                ))}
                <td>
                  <input disabled={p.type !== "number"} value={p.unit ?? ""} onChange={(e) => edit(i, { unit: e.target.value || undefined })} />
                </td>
                <td>
                  <Button size="sm" variant="ghost" tip={t("移除")} onClick={() => put(params.filter((_, n) => n !== i))}>
                    <X />
                  </Button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <Button onClick={() => put([...params, { id: `p${params.length + 1}`, label: t("新参数"), type: "number", ...DEFAULTS.number } as StudioParam])}>
        <Plus />
        {t("添加参数")}
      </Button>
    </div>
  );
}
