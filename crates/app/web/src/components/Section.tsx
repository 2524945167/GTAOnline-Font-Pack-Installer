import type { ReactNode } from "react";
import s from "./Section.module.css";

export function Section({ title, aside, children }: { title?: ReactNode; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className={s.section}>
      {title && (
        <header className={s.head}>
          <h2>{title}</h2>
          {aside}
        </header>
      )}
      <div className={s.card}>{children}</div>
    </section>
  );
}

interface RowProps {
  title: ReactNode;
  desc?: ReactNode;
  icon?: ReactNode;
  control?: ReactNode;
  children?: ReactNode;
  muted?: boolean;
  id?: string;
}

/** One setting: title and description on the left, its control on the right, details below. */
export function Row({ title, desc, icon, control, children, muted, id }: RowProps) {
  return (
    <div className={`${s.row} ${muted ? s.muted : ""}`} data-row={id}>
      <div className={s.main}>
        {icon && <span className={s.icon}>{icon}</span>}
        <div className={s.text}>
          <div className={s.title}>{title}</div>
          {desc && <div className={s.desc}>{desc}</div>}
        </div>
        {control && <div className={s.control}>{control}</div>}
      </div>
      {children && <div className={s.body}>{children}</div>}
    </div>
  );
}
