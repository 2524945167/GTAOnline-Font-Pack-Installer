import { Hammer } from "lucide-react";
import { useEffect } from "react";
import { PageHeader } from "../../features/PageHeader";
import { t } from "../../i18n";
import { useStudio } from "../../state/studio";
import { Editor } from "./Editor";
import { KitList } from "./KitList";
import s from "./Studio.module.css";

export function Studio() {
  const { load, draft } = useStudio();
  useEffect(() => {
    load();
  }, [load]);
  return (
    <>
      <PageHeader icon={<Hammer />} title={t("组件工坊")} subtitle={t("用字体包的所有功能做自己的组件，导出成一键安装的 .gtakit")} />
      <div className={s.layout}>
        <KitList />
        {draft ? <Editor /> : <div className={s.empty}>{t("选择左边的组件，或者新建一个")}</div>}
      </div>
    </>
  );
}
