import { useCallback, useLayoutEffect, useMemo, useRef } from "react";
import type { Param } from "../../api/types";
import { Button } from "../../components/Button";
import { SearchBox } from "../../components/SearchBox";
import { Tag } from "../../components/Tag";
import { t } from "../../i18n";
import { useStore } from "../../state/store";
import {
  catalogOf,
  countSelected,
  findParamByType,
  normalizeSelection,
  orderSelection,
  stylesOf,
} from "./helpers";
import { useTrafficStore } from "./store";
import { matchesQuery, VehicleGrid } from "./VehicleGrid";
import s from "./VehiclePickerBody.module.css";

export function VehiclePickerBody({ param }: { param: Param }) {
  const st = useStore((x) => x.st);
  const rawValue = useStore((x) => x.params[param.id]);
  const params = useStore((x) => x.params);
  const setParam = useStore((x) => x.setParam);

  const catalog = useTrafficStore((x) => x.catalog);
  const query = useTrafficStore((x) => x.query);
  const openGroups = useTrafficStore((x) => x.openGroups);
  const scrollTop = useTrafficStore((x) => x.scrollTop);
  const setQuery = useTrafficStore((x) => x.setQuery);
  const toggleGroup = useTrafficStore((x) => x.toggleGroup);
  const openAppearance = useTrafficStore((x) => x.openAppearance);

  const listRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (listRef.current && scrollTop > 0) {
      listRef.current.scrollTop = scrollTop;
    }
  }, [scrollTop]);

  const catView = catalogOf(param, catalog);
  const selected = useMemo(() => normalizeSelection(param, rawValue, catalog), [param, rawValue, catalog]);
  const styParam = findParamByType(st?.kits ?? [], "vehicleStyles");
  const styles = stylesOf(params, styParam);

  const commit = useCallback(
    (next: Set<string>) => {
      setParam(param.id, orderSelection(next, param, catalog));
    },
    [catalog, param, setParam],
  );

  const applyBatch = useCallback(
    (ids: string[], add: boolean) => {
      if (!ids.length) return;
      const next = new Set(selected);
      for (const id of ids) {
        if (add) next.add(id);
        else next.delete(id);
      }
      commit(next);
    },
    [commit, selected],
  );

  if (!catView) {
    return <p className={s.loading}>{t("正在读取车辆列表…")}</p>;
  }

  const q = query.trim().toLowerCase();
  const available = catView.list.filter((v) => !v.missing);
  const selectedCount = countSelected(param, rawValue, catalog);
  const defaultList = Array.isArray(param.default) ? (param.default as string[]) : [];
  const fewWarning = selectedCount > 0 && selectedCount < 10 && defaultList.length >= 10;
  const emptyError = selectedCount === 0 && (param.min ?? 1) >= 1;

  const selectAll = () => commit(new Set(available.map((v) => v.id)));
  const selectNone = () => commit(new Set());
  const invertAll = () => {
    const next = new Set(selected);
    for (const v of available) {
      if (next.has(v.id)) next.delete(v.id);
      else next.add(v.id);
    }
    commit(next);
  };
  const resetDefault = () => commit(new Set(defaultList));

  return (
    <div className={s.wrap}>
      <div className={s.toolbar}>
        <SearchBox className={s.search} value={query} placeholder={t("搜索车名、厂商或型号")} onChange={setQuery} />
        <div className={s.actions}>
          <Button size="sm" onClick={selectAll}>
            {t("全选")}
          </Button>
          <Button size="sm" onClick={selectNone}>
            {t("全不选")}
          </Button>
          <Button size="sm" onClick={invertAll}>
            {t("反选")}
          </Button>
          <Button size="sm" onClick={resetDefault}>
            {t("恢复默认")}
          </Button>
        </div>
      </div>

      <VehicleGrid
        listRef={listRef}
        classes={catView.classes}
        list={catView.list}
        classOf={catView.key}
        visible={(v) => matchesQuery(v, q)}
        expanded={!!q}
        openGroups={openGroups}
        onToggleGroup={toggleGroup}
        selected={selected}
        onApply={applyBatch}
        marked={(v) => !!styles[v.id]}
        groupTag={(count) => catView.disp && count === 0 && <Tag tone="warn">{t("这类派遣将不会出现")}</Tag>}
        onMenu={styParam ? (v) => openAppearance(v.id, listRef.current?.scrollTop ?? 0) : undefined}
      />

      <p className={s.foot}>
        {fewWarning ? (
          <span className={s.warn}>{t("车型较少，会自动放宽同款车数量")}</span>
        ) : emptyError ? (
          <span className={s.bad}>{t("至少要选 1 辆车")}</span>
        ) : (
          <span>{t("按住拖动可批量勾选，右键车辆可设置外观")}</span>
        )}
      </p>
    </div>
  );
}
