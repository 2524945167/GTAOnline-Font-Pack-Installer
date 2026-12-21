import type { Item, Page } from "../api/types";
import { Section } from "../components/Section";
import { text } from "../i18n";
import { useStore } from "../state/store";
import { ColorsItem } from "./ColorsItem";
import { FeatureItem } from "./FeatureItem";
import { KitRow } from "./KitRow";
import { PageHeader } from "./PageHeader";
import { FontsCard } from "../panels/fonts/FontsCard";

/** Consecutive ordinary items share one card; colour grids stand alone. */
function blocks(items: Item[]) {
  const out: Item[][] = [];
  for (const it of items) {
    const last = out[out.length - 1];
    if (it.type !== "colors" && last && last[0].type !== "colors") last.push(it);
    else out.push([it]);
  }
  return out;
}

export function FeaturePage({ page }: { page: Page }) {
  const model = useStore((x) => x.model)!;
  useStore((x) => x.rev);
  const [on, all] = model.count(page.items);
  const placed = model.kits.filter((k) => k.placement?.page === page.id && !k.placement.item);
  return (
    <>
      <PageHeader page={page} subtitle={`${on} / ${all}`} />
      {blocks(model.shown(page.items)).map((b) =>
        b[0].type === "colors" ? (
          <ColorsItem key={b[0].id} it={b[0]} />
        ) : (
          <Section key={b[0].id}>
            {b.map((it) => (
              <FeatureItem key={it.id} it={it} />
            ))}
          </Section>
        ),
      )}
      {page.id === "fonts" && <FontsCard />}
      {placed.length > 0 && (
        <Section title={text("我的组件")}>
          {placed.map((k) => (
            <KitRow key={k.id} kit={k} />
          ))}
        </Section>
      )}
    </>
  );
}
