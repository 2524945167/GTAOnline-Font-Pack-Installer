import type { ReactNode } from "react";
import type { Page } from "../api/types";
import { text } from "../i18n";
import { pageIcon } from "../layout/icons";
import s from "./PageHeader.module.css";

export function PageHeader({ page, title, subtitle, icon }: { page?: Page; title?: string; subtitle?: ReactNode; icon?: ReactNode }) {
  const Icon = page ? pageIcon(page.id, page.icon) : null;
  return (
    <header className={s.head}>
      <span className={s.icon} style={{ color: page?.color }}>
        {Icon ? <Icon /> : icon}
      </span>
      <div>
        <h1>{title ?? text(page?.name)}</h1>
        {subtitle && <p>{subtitle}</p>}
      </div>
    </header>
  );
}
