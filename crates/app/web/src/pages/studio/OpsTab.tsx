import { Braces, ChevronDown, Plus, X } from "lucide-react";
import { useState } from "react";
import type { OpInfo } from "../../api/studio";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { SearchBox } from "../../components/SearchBox";
import { Tag } from "../../components/Tag";
import { t } from "../../i18n";
import { useStudio } from "../../state/studio";
import { OpForm } from "./OpForm";
import s from "./OpsTab.module.css";

function OpCard({ name, info }: { name: string; info?: OpInfo }) {
  const { draft, change } = useStudio();
  const [open, setOpen] = useState(true);
  const [raw, setRaw] = useState(!info);
  const value = draft!.config[name];
  const set = (v: unknown) => change((k) => ({ ...k, config: { ...k.config, [name]: v } }));
  const drop = () =>
    change((k) => {
      const { [name]: _, ...rest } = k.config;
      return { ...k, config: rest };
    });
  return (
    <section className={s.card}>
      <header className={s.cardHead}>
        <button className={s.toggle} aria-expanded={open} onClick={() => setOpen(!open)}>
          <ChevronDown />
          <code>{name}</code>
          <span>{t(info?.summary ?? "未知操作")}</span>
        </button>
        {info && <Tag>{info.phase}</Tag>}
        <Button size="sm" variant={raw ? "default" : "ghost"} disabled={!info} onClick={() => setRaw(!raw)} tip="JSON">
          <Braces />
        </Button>
        <Button size="sm" variant="ghost" onClick={drop} tip={t("移除")}>
          <X />
        </Button>
      </header>
      {open && (
        <div className={s.cardBody}>
          <OpForm schema={info?.schema ?? {}} value={value} raw={raw} onChange={set} />
        </div>
      )}
    </section>
  );
}

/** An empty value of the type the operation expects. */
const EMPTY: Record<string, unknown> = { array: [], string: "", boolean: true };

function AddDialog({ open, onClose }: { open: boolean; onClose(): void }) {
  const { catalog, draft, change } = useStudio();
  const [q, setQ] = useState("");
  const used = new Set(Object.keys(draft?.config ?? {}));
  const hits = catalog.filter((o) => !o.generator && !used.has(o.name) && `${o.name} ${t(o.summary)}`.toLowerCase().includes(q.toLowerCase()));
  const add = (o: OpInfo) => {
    change((k) => ({ ...k, config: { ...k.config, [o.name]: EMPTY[o.schema.type as string] ?? {} } }));
    onClose();
  };
  return (
    <Dialog open={open} onClose={onClose} title={t("添加操作")} subtitle={t("每种操作在一个组件里只能出现一次")} width={560}>
      <SearchBox className={s.search} autoFocus value={q} placeholder={t("搜索操作")} onChange={setQ} />
      <div className={s.catalog}>
        {hits.map((o) => (
          <button key={o.name} className={s.op} onClick={() => add(o)}>
            <code>{o.name}</code>
            <span>{t(o.summary)}</span>
          </button>
        ))}
      </div>
    </Dialog>
  );
}

export function OpsTab() {
  const { draft, catalog } = useStudio();
  const [adding, setAdding] = useState(false);
  const names = Object.keys(draft!.config ?? {});
  return (
    <div className={s.tab}>
      {names.length === 0 && <p className={s.empty}>{t("还没有操作。操作决定这个组件改游戏里的哪些文件、怎么改")}</p>}
      {names.map((n) => (
        <OpCard key={n} name={n} info={catalog.find((o) => o.name === n)} />
      ))}
      <Button onClick={() => setAdding(true)}>
        <Plus />
        {t("添加操作")}
      </Button>
      <AddDialog open={adding} onClose={() => setAdding(false)} />
    </div>
  );
}
