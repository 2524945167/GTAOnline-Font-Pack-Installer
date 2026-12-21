import { CircleAlert, CircleCheck, Loader } from "lucide-react";
import { Tag } from "../../components/Tag";
import { t } from "../../i18n";
import { useStudio } from "../../state/studio";
import { onlineRisk } from "./onlineLock";
import s from "./TestTab.module.css";

const KIND: Record<string, string> = { add: "新增", added: "新增", edit: "修改", modified: "修改", replace: "替换", replaced: "替换" };

export function TestTab() {
  const { test, busy } = useStudio();
  if (busy === "test")
    return (
      <p className={s.wait}>
        <Loader className={s.spin} />
        {t("正在试合成（不碰游戏文件）…")}
      </p>
    );
  if (!test) return <p className={s.wait}>{t("点上面的「试合成」：在临时目录合成一次，列出这个组件会改哪些文件")}</p>;
  const risky = test.changed.filter((c) => onlineRisk(c.path) === "lock").length;
  return (
    <div className={s.tab}>
      <div className={s.summary}>
        {test.problems.length ? <CircleAlert style={{ color: "var(--bad)" }} /> : <CircleCheck style={{ color: "var(--ok)" }} />}
        <span>
          {test.problems.length ? t("{0} 个问题", test.problems.length) : t("合成成功")} · {t("改动 {0} 个文件", test.changed.length)} ·{" "}
          {t("用时 {0} 秒", (test.ms / 1000).toFixed(1))}
        </span>
        {risky > 0 && <Tag tone="bad">{t("{0} 个会被线上锁校验", risky)}</Tag>}
      </div>
      {test.problems.map((p) => (
        <div key={p} className={s.problem}>
          {p}
        </div>
      ))}
      {!test.problems.length && !test.changed.length && (
        <div className={s.note}>{t("没有文件被改动：检查填的名字是否正确，或者值是不是本来就和原版一样")}</div>
      )}
      {test.notes.map((n) => (
        <div key={n} className={s.note}>
          {n}
        </div>
      ))}
      <ul className={s.files}>
        {test.changed.map((c) => {
          const risk = onlineRisk(c.path);
          return (
            <li key={c.path}>
              <span className={s.kind}>{t(KIND[c.kind] ?? c.kind)}</span>
              <code className="selectable">{c.path}</code>
              {risk === "lock" && <Tag tone="bad">{t("线上锁")}</Tag>}
              {risk === "suspect" && <Tag tone="warn">{t("疑似线上锁")}</Tag>}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
