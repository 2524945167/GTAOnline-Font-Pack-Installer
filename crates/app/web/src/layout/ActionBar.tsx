import * as Popover from "@radix-ui/react-popover";
import { ChevronUp } from "lucide-react";
import { api } from "../api/commands";
import { Button } from "../components/Button";
import { t } from "../i18n";
import { blocker, diff, type DiffLine } from "../model/diff";
import { installRequest, useStore } from "../state/store";
import { vehicleBlocker } from "../panels/traffic/blocker";
import s from "./ActionBar.module.css";

const SIGN: Record<DiffLine["kind"], string> = { add: "+", remove: "−", update: "↑", param: "~" };

function Changes({ lines }: { lines: DiffLine[] }) {
  const go = useStore((x) => x.go);
  return (
    <div className={s.list}>
      {lines.map((l) => (
        <button key={l.key} className={`${s.line} ${s[l.kind]}`} onClick={() => l.page && go(`page:${l.page}`)}>
          <b>{SIGN[l.kind]}</b>
          <span className={s.name}>
            {l.context && <small>{l.context} · </small>}
            {l.name}
          </span>
          {l.detail && <em>{l.detail}</em>}
        </button>
      ))}
    </div>
  );
}

export function ActionBar() {
  const { st, model, params, job, notify } = useStore();
  useStore((x) => x.rev);
  if (!st || !model) return null;
  const lines = diff(st, model, params);
  const why = blocker(st, job?.status === "running") ?? vehicleBlocker();
  const fresh = st.detected.status !== "installer";
  const count = (k: DiffLine["kind"]) => lines.filter((l) => l.kind === k).length;
  const parts = [
    count("add") && t("新增 {0} 项", count("add")),
    count("remove") && t("移除 {0} 项", count("remove")),
    count("update") && t("更新 {0} 项", count("update")),
    count("param") && t("参数已调整"),
  ].filter(Boolean);
  const same = !fresh && parts.length === 0;
  const summary = why
    ? t(why)
    : st.detected.status === "vanilla"
      ? t("游戏目前是原版，将从原版合成")
      : fresh
        ? t("将用原版文件重新合成")
        : same
          ? t("与当前安装相同")
          : parts.join(" · ");
  const install = () => {
    const { kits, params } = installRequest();
    api.install(kits, params).catch((e: Error) => notify(e.message));
  };
  return (
    <footer className={s.bar}>
      <Popover.Root>
        <Popover.Trigger asChild disabled={!lines.length}>
          <button className={`${s.summary} ${why ? s.blocked : ""}`}>
            {lines.length > 0 && <span className={s.badge}>{lines.length}</span>}
            <span>{summary}</span>
            {lines.length > 0 && <ChevronUp />}
          </button>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content className={s.pop} side="top" align="start" sideOffset={8}>
            <div className={s.popHead}>{t("本次改动")}</div>
            <Changes lines={lines} />
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
      <Button variant="primary" disabled={!!why} onClick={install}>
        {same ? t("重新安装") : t("安装")}
      </Button>
    </footer>
  );
}
