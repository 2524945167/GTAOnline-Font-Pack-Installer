import { CircleAlert, CircleCheck, CircleDashed, FolderOpen, RotateCcw } from "lucide-react";
import { useState } from "react";
import { api } from "../api/commands";
import { Button } from "../components/Button";
import { Row, Section } from "../components/Section";
import { t, text } from "../i18n";
import { RestoreDialog } from "../jobs/RestoreDialog";
import { pageIcon } from "../layout/icons";
import { placeOf, SESSION_LOCK } from "../model/diff";
import { useStore } from "../state/store";
import s from "./Overview.module.css";

const ok = <CircleCheck style={{ color: "var(--ok)" }} />;
const idle = <CircleDashed style={{ color: "var(--fg-3)" }} />;
const warn = <CircleAlert style={{ color: "var(--warn)" }} />;
const bad = <CircleAlert style={{ color: "var(--bad)" }} />;

export function Overview() {
  const { st, model, go, notify } = useStore();
  useStore((x) => x.rev);
  const [restoring, setRestoring] = useState(false);
  if (!st || !model) return null;
  const g = st.game;
  const d = st.detected;
  const backed = st.backup["update.rpf"] && st.backup["rpf.cache"];
  const verify = st.verifyGameFiles !== false;
  const lost = d.installed.filter((id) => !model.kit(id) && !st.locked.includes(id) && id !== SESSION_LOCK);
  const locked = [...new Set(st.locked.map((id) => placeOf(model, id)).map((p) => p.context || p.name))];
  const outdated = model.kits.filter((k) => d.installed.includes(k.id) && k.version > (d.versions?.[k.id] ?? k.version));
  const status = {
    installer: [ok, t("已安装 {0} 项功能", d.installed.filter((id) => id !== SESSION_LOCK).length), ""],
    vanilla: [idle, t("原版"), t("还没有安装任何功能")],
    modified: [
      warn,
      t("游戏文件被其他工具改过"),
      t(
        verify
          ? "不是本安装器安装的，识别不出具体功能。安装时会用原版文件重新合成"
          : "不是本安装器安装的，识别不出具体功能。已关闭文件校验，安装时会保留这些改动",
      ),
    ],
    missing: [idle, t("未找到游戏"), ""],
  }[d.status];
  const fail = (e: Error) => notify(e.message);
  return (
    <>
      <header className={s.hero}>
        <h1>{t("GTA5 中文字体包")}</h1>
        <p>
          Rust {st.appVersion ?? st.recode} · {st.test ? t("测试模式") : t("构建 {0}", st.build)}
        </p>
      </header>
      {st.features && (
        <div className={s.pages}>
          {model.pages().map((p) => {
            const [on, all] = model.count(p.items);
            const Icon = pageIcon(p.id, p.icon);
            return (
              all > 0 && (
                <button key={p.id} className={s.page} onClick={() => go(`page:${p.id}`)}>
                  <Icon />
                  <span>{text(p.name)}</span>
                  <b>
                    {on}
                    <small>/{all}</small>
                  </b>
                  <i className={s.meter}>
                    <i style={{ width: `${(on / all) * 100}%` }} />
                  </i>
                </button>
              )
            );
          })}
        </div>
      )}
      <Section title={t("游戏")}>
        <Row
          icon={g.ok ? ok : bad}
          title={t(g.ok ? "游戏目录" : "未找到游戏目录")}
          desc={<span className="selectable">{g.dir ?? t("请指定 GTA5_Enhanced.exe 所在的文件夹")}</span>}
          control={
            <>
              {g.ok && (
                <Button variant="ghost" onClick={() => api.reveal("game").catch(fail)} tip={t("打开游戏目录")}>
                  <FolderOpen />
                </Button>
              )}
              <Button onClick={() => api.pickGame().catch(fail)}>{t(g.ok ? "更改…" : "选择…")}</Button>
            </>
          }
        />
        {g.running && <Row icon={warn} title={t("游戏正在运行")} desc={t("安装或还原前，请先关闭游戏和 Rockstar 启动器")} />}
        <Row
          icon={backed ? ok : idle}
          title={t(st.backupCustom ? "安装前的文件备份" : "原版备份")}
          desc={st.backupCustom ? t("不是原版，是首次安装时游戏里已有的文件") : backed ? "" : t("首次安装时会自动备份原版文件")}
          control={
            <Button variant="danger" disabled={!backed || !g.ok || d.status === "vanilla"} onClick={() => setRestoring(true)}>
              <RotateCcw />
              {t(st.backupCustom ? "还原到备份…" : "还原原版…")}
            </Button>
          }
        />
      </Section>
      <Section title={t("状态")}>
        <Row icon={status[0]} title={status[1]} desc={status[2]} />
        {outdated.length > 0 && <Row icon={warn} title={t("{0} 项功能有新版本", outdated.length)} desc={outdated.map((k) => k.name).join("、")} />}
        {locked.length > 0 && (
          <Row
            icon={warn}
            title={t("已安装的功能里有 {0} 项只能在红玩模式下使用", locked.length)}
            desc={`${locked.join("、")}${t("。重新安装会移除")}`}
          />
        )}
        {lost.length > 0 && (
          <Row icon={warn} title={t("{0} 已安装，但 kits 文件夹里没有", lost.join("、"))} desc={t("重新安装会移除它。想保留，先导入对应的 kit")} />
        )}
      </Section>
      <RestoreDialog open={restoring} onClose={() => setRestoring(false)} />
    </>
  );
}
