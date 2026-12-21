import { Minus, Square, X } from "lucide-react";
import type { MouseEvent } from "react";
import { transport } from "../api/transport";
import { t } from "../i18n";
import { useStore } from "../state/store";
import s from "./TitleBar.module.css";

function GameStatus() {
  const st = useStore((x) => x.st);
  if (!st) return null;
  const g = st.game;
  const verify = st.verifyGameFiles !== false;
  const [tone, label] = !g.ok
    ? ["bad", "未找到游戏目录"]
    : g.exe === "bad" && verify
      ? ["bad", "游戏版本不受支持"]
      : g.exe === "bad"
        ? ["warn", "游戏版本不符，已关闭校验"]
        : g.running
          ? ["warn", "游戏正在运行"]
          : !st.keys.ok
            ? ["bad", "密钥数据不可用"]
            : st.test
              ? ["warn", "测试模式"]
              : ["ok", t("构建 {0}，已核对", st.build)];
  return (
    <>
      <span className={`${s.status} ${s[tone]}`} data-tip={g.dir}>
        <i />
        {t(label)}
      </span>
      {st.redMode && <span className={`${s.status} ${s.red}`}>{t("红玩模式")}</span>}
    </>
  );
}

export function TitleBar() {
  const win = transport.window;
  const drag = (e: MouseEvent) => {
    if (e.button === 0 && !(e.target as Element).closest("button, a, input")) win?.startDragging();
  };
  return (
    <header className={s.bar} onMouseDown={drag} onDoubleClick={(e) => !(e.target as Element).closest("button, a, input") && win?.toggleMaximize()}>
      <span className={s.brand}>
        <img src="/icon.png" alt="" />
        {t("GTA5 中文字体包")}
      </span>
      <GameStatus />
      {win && (
        <span className={s.controls}>
          <button aria-label={t("最小化")} onClick={() => win.minimize()}>
            <Minus />
          </button>
          <button aria-label={t("最大化")} onClick={() => win.toggleMaximize()}>
            <Square />
          </button>
          <button aria-label={t("关闭")} className={s.close} onClick={() => win.close()}>
            <X />
          </button>
        </span>
      )}
    </header>
  );
}
