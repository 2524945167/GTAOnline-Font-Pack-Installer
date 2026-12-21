import { SearchX } from "lucide-react";
import { Section } from "../components/Section";
import { FeatureItem } from "../features/FeatureItem";
import { KitRow } from "../features/KitRow";
import { t, text } from "../i18n";
import { useStore } from "../state/store";
import s from "./Search.module.css";

export function Search() {
  const { model, query } = useStore();
  useStore((x) => x.rev);
  const q = query.trim().toLowerCase();
  const hit = (...parts: (string | undefined)[]) => parts.join(" ").toLowerCase().includes(q);
  const pages = model!
    .pages()
    .map((p) => ({
      p,
      items: model!
        .shown(p.items)
        .filter((it) => it.type !== "colors" && hit(text(it.name), text(it.tip), ...(it.options ?? []).map((o) => text(o.name)), ...(it.children ?? []).map((c) => text(c.name)))),
    }))
    .filter((x) => x.items.length);
  const kits = model!.orphans().filter((k) => hit(k.name, k.desc, k.id));
  if (!pages.length && !kits.length)
    return (
      <div className={s.empty}>
        <SearchX />
        <b>{t("没有找到与“{0}”有关的功能", query)}</b>
      </div>
    );
  return (
    <>
      {pages.map(({ p, items }) => (
        <Section key={p.id} title={text(p.name)}>
          {items.map((it) => (
            <FeatureItem key={it.id} it={it} />
          ))}
        </Section>
      ))}
      {kits.length > 0 && (
        <Section title={t("我的组件")}>
          {kits.map((k) => (
            <KitRow key={k.id} kit={k} />
          ))}
        </Section>
      )}
    </>
  );
}
