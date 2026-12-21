import type { Kit } from "../api/types";
import { Row } from "../components/Section";
import { Switch } from "../components/Switch";
import { Tag } from "../components/Tag";
import { t } from "../i18n";
import { useStore } from "../state/store";
import { ParamPanel } from "./ParamPanel";

export const sizeText = (n: number) =>
  n >= 1 << 30 ? `${(n / 2 ** 30).toFixed(1)} GB` : n >= 1 << 20 ? `${(n / 2 ** 20).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;

/** A kit outside features.json: one switch, its tags and its parameters. */
export function KitRow({ kit }: { kit: Kit }) {
  const { model, st, edit } = useStore();
  const on = model!.sel.has(kit.id);
  const installed = st!.detected.status === "installer" && st!.detected.installed.includes(kit.id);
  const outdated = installed && kit.version > (st!.detected.versions?.[kit.id] ?? kit.version);
  return (
    <Row
      id={kit.id}
      title={
        <>
          {kit.name}
          {installed && <Tag tone={outdated ? "info" : "ok"}>{t(outdated ? "有新版本" : "已安装")}</Tag>}
          {kit.external && <Tag>{t("外部包")}</Tag>}
          {kit.tags?.map((x) => <Tag key={x}>{x}</Tag>)}
          {kit.size >= 50 << 20 && <Tag>{sizeText(kit.size)}</Tag>}
        </>
      }
      desc={kit.problem ? <span style={{ color: "var(--warn)" }}>{kit.problem}</span> : kit.desc}
      control={<Switch checked={on} disabled={!!kit.problem} onChange={(v) => edit((x) => x.toggleKit(kit.id, v))} label={kit.name} />}
    >
      {on && <ParamPanel kitId={kit.id} colors />}
    </Row>
  );
}
