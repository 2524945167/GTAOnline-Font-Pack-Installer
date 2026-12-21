import { Package } from "lucide-react";
import { api } from "../api/commands";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { sizeText } from "../features/KitRow";
import { t } from "../i18n";
import { installRequest, updateAsking, useStore } from "../state/store";
import s from "./PendingDialog.module.css";

/** A .gtakit waiting for confirmation before it is imported. */
export function PendingDialog() {
  const { pending: p, job, update, updatePostponed, notify } = useStore();
  if (!p || job || updateAsking(update, updatePostponed)) return null;
  const fail = (e: Error) => notify(e.message);
  const discard = () => api.kitDiscard().then(() => useStore.setState({ pending: null }), fail);
  const status =
    p.current == null
      ? t("新功能")
      : p.current < p.version
        ? t("更新：v{0} → v{1}", p.current, p.version)
        : p.current === p.version
          ? t("已有同版本 v{0}，将重新导入", p.current)
          : t("比已有的 v{0} 旧，将替换为 v{1}", p.current, p.version);
  const ok = !p.problem && (!p.required || p.patch);
  const installNow = () => {
    const { kits, params } = installRequest();
    api.kitImportInstall(kits, params).catch(fail);
  };
  return (
    <Dialog
      open
      onClose={discard}
      icon={<Package />}
      title={p.name}
      subtitle={`v${p.version} · ${p.group ?? t(p.required ? "基础" : "其他")} · ${sizeText(p.size)} · ${t("{0} 个文件", p.files)}`}
      actions={
        <>
          <Button onClick={discard}>{t("取消")}</Button>
          {p.autoInstall ? (
            <>
              <Button disabled={!ok} onClick={() => api.kitImport().catch(fail)}>
                {t("只导入")}
              </Button>
              <Button variant="primary" disabled={!ok || p.patch} onClick={installNow}>
                {t("导入并安装")}
              </Button>
            </>
          ) : (
            <Button variant="primary" disabled={!ok} onClick={() => api.kitImport().catch(fail)}>
              {t("导入")}
            </Button>
          )}
        </>
      }
    >
      {p.desc && <p className={s.desc}>{p.desc}</p>}
      <dl className={s.facts}>
        <dt>{t("状态")}</dt>
        <dd>{status}</dd>
        <dt>{t("需要安装器")}</dt>
        <dd className={p.problem ? s.no : undefined}>{t("v{0} 及以上", p.minInstaller)}</dd>
        <dt>{t("文件")}</dt>
        <dd className="selectable">{p.file}</dd>
      </dl>
      {p.problem && <p className={s.warn}>{p.problem}</p>}
      {!p.problem && p.patch && <p className={s.hint}>{t("一次性补丁：导入后立即写入游戏，不会出现在组件列表里")}</p>}
      {!p.problem && !p.patch && p.required && <p className={s.warn}>{t("基础包只能随安装器一起更新")}</p>}
    </Dialog>
  );
}
