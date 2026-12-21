import { Download, Hammer, LayoutGrid, Package, Settings } from "lucide-react";
import type { ReactNode } from "react";
import { SearchBox } from "../components/SearchBox";
import { t, text } from "../i18n";
import { updating, useStore } from "../state/store";
import { pageIcon } from "./icons";
import s from "./Sidebar.module.css";

function NavItem({ route, icon, label, extra }: { route: string; icon: ReactNode; label: string; extra?: ReactNode }) {
  const current = useStore((x) => x.route === route && !x.query);
  const go = useStore((x) => x.go);
  return (
    <button className={s.item} aria-current={current ? "page" : undefined} onClick={() => go(route)}>
      {icon}
      <span className={s.label}>{label}</span>
      {extra}
    </button>
  );
}

export function Sidebar() {
  const { st, model, query, search } = useStore();
  useStore((x) => x.rev);
  const update = useStore((x) => x.update);
  if (!st || !model) return <nav className={s.side} />;
  const mine = model.orphans().length;
  const hasUpdate = updating(update);
  return (
    <nav className={s.side} aria-label={t("分区")}>
      <SearchBox className={s.search} value={query} placeholder={t("搜索功能")} onChange={search} />
      <NavItem route="overview" icon={<LayoutGrid />} label={t("概览")} />
      <div className={s.group}>{t("功能")}</div>
      {model.pages().map((p) => {
        const [on, all] = model.count(p.items);
        const Icon = pageIcon(p.id, p.icon);
        return (
          <NavItem
            key={p.id}
            route={`page:${p.id}`}
            icon={<Icon />}
            label={text(p.name)}
            extra={all > 0 && <span className={s.count}>{`${on}/${all}`}</span>}
          />
        );
      })}
      <NavItem
        route="mine"
        icon={<Package />}
        label={t("我的组件")}
        extra={mine > 0 && <span className={s.count}>{mine}</span>}
      />
      <NavItem route="studio" icon={<Hammer />} label={t("组件工坊")} />
      <div className={s.spacer} />
      <NavItem route="updates" icon={<Download />} label={t("更新")} extra={hasUpdate && <i className={s.dot} />} />
      <NavItem route="settings" icon={<Settings />} label={t("设置")} />
      <div className={s.version}>
        Rust {st.appVersion ?? st.recode} · {st.test ? t("测试模式") : t("构建 {0}", st.build)}
      </div>
    </nav>
  );
}
