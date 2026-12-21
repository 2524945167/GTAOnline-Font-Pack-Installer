import { CircleAlert, Download, ExternalLink } from "lucide-react";
import { api } from "../api/commands";
import type { UpdateState } from "../api/types";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { sizeText } from "../features/KitRow";
import { notesOf, t } from "../i18n";
import { canPostpone, updateAsking, useStore } from "../state/store";
import s from "./UpdateDialog.module.css";

function Progress({ u }: { u: UpdateState }) {
  const p = u.progress ?? { done: 0, total: 0 };
  const pct = p.total ? Math.min(100, Math.floor((p.done / p.total) * 100)) : 0;
  return (
    <div className={s.progress}>
      <div className={s.bar}>
        <i style={{ width: `${pct}%` }} />
      </div>
      <div className={s.nums}>
        <span>
          {sizeText(p.done)} / {sizeText(p.total)}
        </span>
        <span>{u.retrying ? t("网络中断，正在重试…") : p.speed ? `${sizeText(p.speed)}/s` : ""}</span>
      </div>
    </div>
  );
}

/** Offers an optional update, and covers the window while a new version goes in. */
export function UpdateDialog() {
  const { update: u, updatePostponed, job, notify, runUpdate } = useStore();
  if (!u || !updateAsking(u, updatePostponed) || job?.status === "running") return null;
  const notes = notesOf(u.notes);
  const stopped = !!u.error || u.restart === false;
  const free = canPostpone(u);
  const postpone = () => useStore.setState({ updatePostponed: true });
  const subtitle =
    u.restart === false
      ? "更新完成，请关闭窗口后重新打开"
      : u.state === "error"
        ? "下载更新失败，请检查网络"
        : u.error
          ? "更新没有完成"
          : free
            ? "更新后会自动重新打开"
            : u.state === "downloading" || u.state === "available"
              ? "正在下载，完成后会自动重新打开"
              : "正在更新，马上会自动重新打开";
  const fail = (e: Error) => notify(e.message);
  return (
    <Dialog
      open
      onClose={free ? postpone : undefined}
      icon={stopped ? <CircleAlert style={{ color: "var(--warn)" }} /> : <Download />}
      title={t("更新到 Rust {0}", u.latest ?? "")}
      subtitle={t(subtitle)}
      actions={
        (free || u.error) && (
          <>
            {u.error && (
              <Button variant="ghost" onClick={() => api.updatePage().catch(fail)}>
                <ExternalLink />
                GitHub
              </Button>
            )}
            {free && <Button onClick={postpone}>{t("稍后")}</Button>}
            <Button variant="primary" onClick={runUpdate}>
              {t(u.error ? "重试" : "立即更新")}
            </Button>
          </>
        )
      }
    >
      {u.state === "downloading" && <Progress u={u} />}
      {u.error && <p className={`${s.error} selectable`}>{u.error}</p>}
      {notes.length > 0 && (
        <ul className={s.notes}>
          {notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}
