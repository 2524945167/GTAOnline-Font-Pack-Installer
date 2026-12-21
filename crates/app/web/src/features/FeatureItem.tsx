import type { Item } from "../api/types";
import { Chips } from "../components/Chips";
import { Segmented } from "../components/Segmented";
import { Row } from "../components/Section";
import { Switch } from "../components/Switch";
import { Tag } from "../components/Tag";
import { text } from "../i18n";
import { useStore } from "../state/store";
import { ParamPanel } from "./ParamPanel";
import s from "./FeatureItem.module.css";

const sizeText = (n: number) => (n >= 1 << 30 ? `${(n / 2 ** 30).toFixed(1)} GB` : `${Math.round(n / 2 ** 20)} MB`);

function Choice({ it }: { it: Item }) {
  const { model, edit } = useStore();
  const m = model!;
  const active = m.active(it);
  const options = it.options!.filter(m.optionPresent);
  const panel = active?.panel && m.sel.has(active.panel) ? active.panel : null;
  const big = active?.size ? m.kit(active.size) : undefined;
  return (
    <Row
      id={it.id}
      title={
        <>
          {text(it.name)}
          {it.beta && <Tag tone="info">Beta</Tag>}
          {big && m.sel.has(big.id) && <Tag>{sizeText(big.size)}</Tag>}
        </>
      }
      desc={text(active?.tip) || text(it.tip)}
    >
      <Segmented
        label={text(it.name)}
        value={active?.id}
        options={options.map((o) => ({
          id: o.id,
          label: text(o.name),
          disabled: m.locked(o),
          tip: text(o.tip),
          brand: o.brand,
        }))}
        onChange={(id) => edit((x) => x.pick(it.id, id))}
      />
      {panel && (
        <div className={s.panel}>
          <ParamPanel kitId={panel} />
        </div>
      )}
    </Row>
  );
}

function Toggle({ it }: { it: Item }) {
  const { model, edit } = useStore();
  const m = model!;
  const on = !!m.value(it);
  const children = it.children?.filter((c) => m.present(c.kits)) ?? [];
  const panel = it.panel && on && m.sel.has(it.panel) ? it.panel : null;
  return (
    <Row
      id={it.id}
      title={
        <>
          {text(it.name)}
          {it.beta && <Tag tone="info">Beta</Tag>}
        </>
      }
      desc={text(it.tip)}
      control={<Switch checked={on} onChange={(v) => edit((x) => x.flip(it.id, v))} label={text(it.name)} />}
    >
      {children.length > 0 && (
        <Chips
          items={children.map((c) => ({
            id: c.id,
            label: text(c.name),
            checked: c.kits.some((k) => m.sel.has(k)),
            tip: text(c.tip),
          }))}
          onToggle={(id, on) => edit((x) => x.flipChild(id, on))}
        />
      )}
      {panel && (
        <div className={s.panel}>
          <ParamPanel kitId={panel} />
        </div>
      )}
    </Row>
  );
}

export function FeatureItem({ it }: { it: Item }) {
  return it.type === "choice" ? <Choice it={it} /> : <Toggle it={it} />;
}
