import { Check, ChevronRight, CircleAlert, CircleCheck, Copy, Loader, X } from "lucide-react";
import { useState } from "react";
import { api } from "../api/commands";
import type { Job, JobStep } from "../api/types";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { t } from "../i18n";
import { useStore } from "../state/store";
import s from "./JobDialog.module.css";

const secs = (ms: number) =>
  ms < 1000 ? t("1 秒内") : ms < 60000 ? t("{0} 秒", (ms / 1000).toFixed(1)) : t("{0} 分 {1} 秒", Math.floor(ms / 60000), Math.round((ms % 60000) / 1000));

function Step({ step, last, job }: { step: JobStep; last: boolean; job: Job }) {
  const live = step.state === "run";
  return (
    <li className={`${s.step} ${s[step.state]}`}>
      <span className={s.mark}>{step.state === "done" ? <Check /> : step.state === "error" ? <X /> : <Loader className={s.spin} />}</span>
      <span className={s.label}>{step.label}</span>
      <span className={s.time}>{live ? (step.pct != null ? `${step.pct}%` : "") : step.ms != null ? secs(step.ms) : ""}</span>
      {live && step.pct != null && (
        <div className={s.bar}>
          <i style={{ width: `${step.pct}%` }} />
        </div>
      )}
      {live && last && job.kind === "install" && job.lastLog && <div className={s.sub}>{job.lastLog}</div>}
    </li>
  );
}

function heading(job: Job, test: boolean, custom: boolean): [string, string] {
  const result = job.result as { unchanged?: boolean; name?: string } | string | undefined;
  const unchanged = typeof result === "object" && result?.unchanged;
  if (job.status === "running")
    return {
      install: ["正在安装", "请不要关闭窗口，也不要启动游戏"],
      restore: [custom ? "正在还原到备份" : "正在还原原版", "请不要关闭窗口"],
      import: ["正在导入", "正在解压并校验文件"],
    }[job.kind] as [string, string];
  if (job.status === "error")
    return [
      { install: "安装失败", restore: "还原失败", import: "导入失败" }[job.kind],
      job.kind === "import" ? "kits 文件夹没有改动" : job.touched ? "写入游戏文件时出错" : "游戏文件没有改动",
    ];
  if (job.kind === "install")
    return unchanged
      ? ["所选组件已是最新安装状态", "组件与设置一致，已跳过合成。"]
      : test
        ? ["合成完成", t("测试模式：结果在 {0}，游戏目录没有改动", String(result ?? ""))]
        : ["安装完成", "可以启动游戏了。想改选项时再打开安装器即可"];
  if (job.kind === "restore") return [custom ? "已还原到备份" : "已还原为原版", "所有功能已移除"];
  return [t("已导入「{0}」", (result as { name?: string })?.name ?? ""), "勾选并点「安装」后生效"];
}

export function JobDialog() {
  const { job, st, notify } = useStore();
  const [log, setLog] = useState(false);
  if (!job || !st) return null;
  const run = job.status === "running";
  const err = job.status === "error";
  const [title, sub] = heading(job, st.test, !!st.backupCustom);
  const close = () => api.jobClear().then(() => useStore.setState({ job: null }), (e: Error) => notify(e.message));
  const icon = run ? <Loader className={s.spin} /> : err ? <CircleAlert style={{ color: "var(--bad)" }} /> : <CircleCheck style={{ color: "var(--ok)" }} />;
  return (
    <Dialog
      open
      onClose={run ? undefined : close}
      icon={icon}
      title={t(title)}
      subtitle={t(sub) + (!run && !err && job.ms ? ` · ${t("用时 {0}", secs(job.ms))}` : "")}
      width={500}
      actions={
        !run && (
          <>
            {err && (
              <Button variant="ghost" onClick={() => navigator.clipboard.writeText(job.message ?? "")}>
                <Copy />
                {t("拷贝错误信息")}
              </Button>
            )}
            <Button variant="primary" onClick={close}>
              {t(err ? "好" : "完成")}
            </Button>
          </>
        )
      }
    >
      <ol className={s.steps}>
        {job.steps.map((step, i) => (
          <Step key={i} step={step} last={i === job.steps.length - 1} job={job} />
        ))}
      </ol>
      {job.notes.map((n) => (
        <div key={n} className={s.note}>
          <CircleAlert />
          <span>{n.replace(/^\[警告\]\s*/, "")}</span>
        </div>
      ))}
      {err && <pre className={`${s.error} selectable`}>{job.message}</pre>}
      {job.kind === "install" && (job.log?.length ?? 0) > 0 && (
        <details className={s.log} open={log} onToggle={(e) => setLog((e.target as HTMLDetailsElement).open)}>
          <summary>
            <ChevronRight />
            {t("详细信息")}
          </summary>
          <pre className="selectable">{job.log!.join("\n")}</pre>
        </details>
      )}
    </Dialog>
  );
}
