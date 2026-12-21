import type { KitJson } from "../../api/studio";
import type { Lang } from "../../api/types";
import { Field, TextArea } from "../../components/Field";
import { Select } from "../../components/Select";
import { Segmented } from "../../components/Segmented";
import { LANG_NAMES, t, text } from "../../i18n";
import { useStore } from "../../state/store";
import { useStudio } from "../../state/studio";
import s from "./InfoTab.module.css";

const LANGS = Object.keys(LANG_NAMES) as Lang[];
const perLang = (v: KitJson["name"] | undefined): Record<string, string> => (typeof v === "string" ? { zh_CN: v } : (v ?? {}));

function Localized({ label, value, onChange, area }: { label: string; value: KitJson["name"] | undefined; onChange(v: Record<string, string>): void; area?: boolean }) {
  const map = perLang(value);
  const set = (l: Lang, v: string) => {
    const next = { ...map, [l]: v };
    if (!v) delete next[l];
    onChange(next);
  };
  return (
    <fieldset className={s.group}>
      <legend>{label}</legend>
      <div className={s.langs}>
        {LANGS.map((l) =>
          area ? (
            <TextArea key={l} label={LANG_NAMES[l]} rows={2} value={map[l] ?? ""} onChange={(v) => set(l, v)} />
          ) : (
            <Field key={l} label={LANG_NAMES[l]} value={map[l] ?? ""} onChange={(e) => set(l, e.target.value)} />
          ),
        )}
      </div>
    </fieldset>
  );
}

export function InfoTab() {
  const { draft, change } = useStudio();
  const pages = useStore((x) => x.st?.features?.pages ?? []);
  const kit = draft!;
  const page = pages.find((p) => p.id === kit.placement?.page);
  const set = (patch: Partial<KitJson>) => change((k) => ({ ...k, ...patch }));
  return (
    <div className={s.tab}>
      <Localized label={t("名称")} value={kit.name} onChange={(name) => set({ name })} />
      <Localized label={t("说明")} value={kit.desc} area onChange={(desc) => set({ desc })} />
      <div className={s.row}>
        <Field label={t("版本")} inputMode="numeric" value={kit.version ?? 1} onChange={(e) => set({ version: Number(e.target.value.replace(/\D/g, "")) || 1 })} />
        <Field label={t("标签")} value={(kit.tags ?? []).join(", ")} hint={t("用逗号分隔")} onChange={(e) => set({ tags: e.target.value.split(/[,，]\s*/).filter(Boolean) })} />
      </div>
      <fieldset className={s.group}>
        <legend>{t("显示位置")}</legend>
        <p className={s.hint}>{t("不指定时显示在「我的组件」。指定页面后，组件会作为一个开关出现在那一页的末尾")}</p>
        <div className={s.row}>
          <div className={s.select}>
            <span>{t("页面")}</span>
            <Select
              label={t("页面")}
              value={kit.placement?.page ?? ""}
              options={[{ value: "", label: t("我的组件") }, ...pages.map((p) => ({ value: p.id, label: text(p.name) }))]}
              onChange={(id) => set({ placement: id ? { page: id } : null })}
            />
          </div>
          {page && (
            <div className={s.select}>
              <span>{t("挂在选项下")}</span>
              <Select
                label={t("挂在选项下")}
                value={kit.placement?.item ?? ""}
                options={[
                  { value: "", label: t("不挂，单独一个开关") },
                  ...page.items.filter((i) => i.type === "choice").map((i) => ({ value: i.id, label: text(i.name) })),
                ]}
                onChange={(id) => set({ placement: { page: page.id, ...(id ? { item: id, as: "option" as const } : {}) } })}
              />
            </div>
          )}
        </div>
      </fieldset>
      <fieldset className={s.group}>
        <legend>{t("导入方式")}</legend>
        <Segmented
          label={t("导入方式")}
          value={kit.autoInstall ? "auto" : "manual"}
          options={[
            { id: "auto", label: t("一键安装") },
            { id: "manual", label: t("只导入") },
          ]}
          onChange={(id) => set({ autoInstall: id === "auto" })}
        />
      </fieldset>
    </div>
  );
}
