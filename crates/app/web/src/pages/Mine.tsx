import { FolderOpen, Package, Upload } from "lucide-react";
import { api } from "../api/commands";
import { Button } from "../components/Button";
import { Section } from "../components/Section";
import { BuiltInKits } from "../features/BuiltInKits";
import { KitRow } from "../features/KitRow";
import { PageHeader } from "../features/PageHeader";
import { t } from "../i18n";
import { useStore } from "../state/store";
import s from "./Mine.module.css";

/** Imported and studio kits with their switches, then where to find every built-in one. */
export function Mine() {
  const { model, notify } = useStore();
  useStore((x) => x.rev);
  const kits = model!.orphans();
  const fail = (e: Error) => notify(e.message);
  return (
    <>
      <PageHeader icon={<Package />} title={t("我的组件")} subtitle={t("导入的、组件工坊做的和安装器自带的组件")} />
      <div className={s.drop}>
        <Upload />
        <p>
          <b>{t("把 .gtakit 文件拖进窗口")}</b>
          {t("导入前会先显示内容")}
        </p>
        <Button onClick={() => api.kitPick().catch(fail)}>{t("选择文件…")}</Button>
      </div>
      {kits.length > 0 && (
        <Section
          title={t("{0} 个导入或自己做的组件", kits.length)}
          aside={
            <Button size="sm" variant="ghost" onClick={() => api.reveal("kits").catch(fail)}>
              <FolderOpen />
              {t("打开 kits 文件夹")}
            </Button>
          }
        >
          {kits.map((k) => (
            <KitRow key={k.id} kit={k} />
          ))}
        </Section>
      )}
      <BuiltInKits />
    </>
  );
}
