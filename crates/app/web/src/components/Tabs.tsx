import s from "./Tabs.module.css";

interface Props<T extends string> {
  value: T;
  tabs: { id: T; label: string; badge?: number }[];
  onChange(id: T): void;
}

export function Tabs<T extends string>({ value, tabs, onChange }: Props<T>) {
  return (
    <div className={s.tabs} role="tablist">
      {tabs.map((tab) => (
        <button key={tab.id} role="tab" aria-selected={tab.id === value} className={s.tab} onClick={() => onChange(tab.id)}>
          {tab.label}
          {!!tab.badge && <span className={s.badge}>{tab.badge}</span>}
        </button>
      ))}
    </div>
  );
}
