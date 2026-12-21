import { flushSync } from "react-dom";
import type { Item, Kit, Page } from "../api/types";
import { Row, Section } from "../components/Section";
import { t, text } from "../i18n";
import { pageIcon } from "../layout/icons";
import { useStore } from "../state/store";
import s from "./BuiltInKits.module.css";

/** Every kit that comes with the installer, grouped by the page it is set on; a click goes there. */
export function BuiltInKits() {
  const model = useStore((x) => x.model)!;
  const go = useStore((x) => x.go);
  useStore((x) => x.rev);
  const groups = model.places().filter((g) => g.kits.length);
  const open = (page: Page, it: Item) => {
    flushSync(() => go(`page:${page.id}`));
    document.querySelector(`[data-row="${it.id}"]`)?.scrollIntoView({ block: "center" });
  };
  const card = (page: Page, it: Item, kit: Kit) => {
    const place = model.hidden(it) ? t("当前选择下不可用") : text(it.name);
    return (
      <button key={kit.id} type="button" className={s.kit} onClick={() => open(page, it)}>
        <span className={s.name}>{kit.name}</span>
        {place !== kit.name && <small>{place}</small>}
        {model.sel.has(kit.id) && <em>{t("已启用")}</em>}
      </button>
    );
  };
  return (
    <Section
      title={t(
        "{0} 个自带组件",
        groups.reduce((sum, g) => sum + g.kits.length, 0),
      )}
      aside={<small className={s.hint}>{t("点一下到它所在的页面")}</small>}
    >
      {groups.map(({ page, kits }) => {
        const Icon = pageIcon(page.id, page.icon);
        return (
          <Row key={page.id} icon={<Icon />} title={text(page.name)}>
            <div className={s.grid}>{kits.map(({ it, kit }) => card(page, it, kit))}</div>
          </Row>
        );
      })}
    </Section>
  );
}
