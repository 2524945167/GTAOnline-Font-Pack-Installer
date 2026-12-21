import { FlaskConical, PackageOpen, Save, Trash2 } from "lucide-react";
import { useState } from "react";
import { studio } from "../../api/studio";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Switch } from "../../components/Switch";
import { Tabs } from "../../components/Tabs";
import { t } from "../../i18n";
import { useStore } from "../../state/store";
import { useStudio } from "../../state/studio";
import { FilesTab } from "./FilesTab";
import { InfoTab } from "./InfoTab";
import { OpsTab } from "./OpsTab";
import { ParamsTab } from "./ParamsTab";
import { TestTab } from "./TestTab";
import s from "./Editor.module.css";

type Tab = "info" | "ops" | "params" | "files" | "test";

function ExportDialog({ open, onClose }: { open: boolean; onClose(): void }) {
  const { id, draft, dirty, save } = useStudio();
  const notify = useStore((x) => x.notify);
  const [auto, setAuto] = useState(draft?.autoInstall ?? true);
  const go = async () => {
    onClose();
    if (dirty) await save();
    studio.export(id!, auto).then((r) => r.path && notify(t("已导出到 {0}", r.path), true), (e: Error) => notify(e.message));
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      icon={<PackageOpen />}
      title={t("导出 .gtakit")}
      subtitle={t("别人双击这个文件就能导入")}
      actions={
        <>
          <Button onClick={onClose}>{t("取消")}</Button>
          <Button variant="primary" onClick={go}>
            {t("导出…")}
          </Button>
        </>
      }
    >
      <label className={s.option}>
        <div>
          <b>{t("一键安装")}</b>
          <p>{t("打开后主按钮是「导入并安装」：导入、勾选、立即安装")}</p>
        </div>
        <Switch checked={auto} onChange={setAuto} />
      </label>
    </Dialog>
  );
}

export function Editor() {
  const { draft, files, dirty, busy, save, remove, runTest, test, problems } = useStudio();
  const [tab, setTab] = useState<Tab>("ops");
  const [exporting, setExporting] = useState(false);
  const [deleting, setDeleting] = useState(false);
  if (!draft) return null;
  const ops = Object.keys(draft.config ?? {}).length;
  return (
    <div className={s.editor}>
      <header className={s.head}>
        <div className={s.title}>
          <h2>{typeof draft.name === "string" ? draft.name : (draft.name.zh_CN ?? draft.id)}</h2>
          <code>{draft.id}</code>
          {dirty && <span className={s.dirty}>{t("未保存")}</span>}
        </div>
        <div className={s.actions}>
          <Button variant="ghost" onClick={() => setDeleting(true)} tip={t("删除")}>
            <Trash2 />
          </Button>
          <Button disabled={!dirty || !!busy} onClick={save}>
            <Save />
            {t("保存")}
          </Button>
          <Button
            disabled={!!busy}
            onClick={() => {
              setTab("test");
              runTest();
            }}
          >
            <FlaskConical />
            {t("试合成")}
          </Button>
          <Button variant="primary" disabled={!!busy} onClick={() => setExporting(true)}>
            <PackageOpen />
            {t("导出")}
          </Button>
        </div>
      </header>
      {problems.length > 0 && (
        <ul className={s.problems}>
          {problems.map((p) => (
            <li key={p}>{p}</li>
          ))}
        </ul>
      )}
      <Tabs<Tab>
        value={tab}
        onChange={setTab}
        tabs={[
          { id: "ops", label: t("操作"), badge: ops },
          { id: "params", label: t("参数"), badge: draft.params?.length },
          { id: "files", label: t("文件"), badge: files.length },
          { id: "info", label: t("信息") },
          { id: "test", label: t("试合成"), badge: test?.changed.length },
        ]}
      />
      <div className={s.body}>
        {tab === "info" && <InfoTab />}
        {tab === "ops" && <OpsTab />}
        {tab === "params" && <ParamsTab />}
        {tab === "files" && <FilesTab />}
        {tab === "test" && <TestTab />}
      </div>
      <ExportDialog open={exporting} onClose={() => setExporting(false)} />
      <Dialog
        open={deleting}
        onClose={() => setDeleting(false)}
        icon={<Trash2 />}
        title={t("删除「{0}」？", draft.id)}
        subtitle={t("组件目录会被整个删除，不能恢复")}
        actions={
          <>
            <Button onClick={() => setDeleting(false)}>{t("取消")}</Button>
            <Button
              variant="danger"
              onClick={() => {
                setDeleting(false);
                remove();
              }}
            >
              {t("删除")}
            </Button>
          </>
        }
      />
    </div>
  );
}
