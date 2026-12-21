import { useCallback, useMemo, useRef, useState } from "react";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { SearchBox } from "../../components/SearchBox";
import { Switch } from "../../components/Switch";
import { t, text } from "../../i18n";
import { matchesQuery, VehicleGrid } from "../traffic/VehicleGrid";
import s from "./HandlingDialog.module.css";
import { HandlingEditor } from "./HandlingEditor";
import { type Edits, type HandlingCatalog, type HandlingVehicle, without } from "./model";
import { StockTable } from "./StockTable";
import { useHandlingCatalog } from "./useHandlingCatalog";
import { type StatKind, type Wording, wording } from "./wording";

interface Props {
  kind: StatKind;
  title: string;
  initial: Edits;
  onCancel(): void;
  onDone(edits: Edits): void;
}

const matches = (v: HandlingVehicle, q: string) =>
  matchesQuery(v, q) || v.models.some((m) => matchesQuery({ ...m, class: v.class }, q));

export function HandlingDialog({ kind, title, initial, onCancel, onDone }: Props) {
  const catalog = useHandlingCatalog(kind);
  const words = wording(kind);
  const [edits, setEdits] = useState(initial);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  return (
    <Dialog
      open
      width={1120}
      onClose={onCancel}
      title={title}
      subtitle={
        catalog ? `${t("已改")} ${Object.keys(edits).length} / ${catalog.vehicles.length}` : words.loading
      }
      actions={
        <>
          <Button onClick={onCancel}>{t("取消")}</Button>
          <Button variant="primary" onClick={() => onDone(edits)}>
            {t("完成")}
          </Button>
        </>
      }
    >
      <div className={s.shell}>
        {catalog && (
          <>
            <Picker catalog={catalog} edits={edits} words={words} selected={selected} onSelect={setSelected} />
            <Detail catalog={catalog} edits={edits} words={words} selected={selected} onEdit={setEdits} />
          </>
        )}
      </div>
    </Dialog>
  );
}

interface PickerProps {
  catalog: HandlingCatalog;
  edits: Edits;
  words: Wording;
  selected: Set<string>;
  onSelect: React.Dispatch<React.SetStateAction<Set<string>>>;
}

function Picker({ catalog, edits, words, selected, onSelect }: PickerProps) {
  const listRef = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [editedOnly, setEditedOnly] = useState(false);
  const [openGroups, setOpenGroups] = useState<Record<string, boolean>>({});
  const q = query.trim().toLowerCase();
  const listed = useMemo(
    () => catalog.vehicles.filter((v) => (!editedOnly || !!edits[v.id]) && matches(v, q)),
    [catalog, edits, editedOnly, q],
  );

  const apply = useCallback(
    (ids: string[], add: boolean) =>
      onSelect((prev) => {
        const next = new Set(prev);
        for (const id of ids) {
          if (add) next.add(id);
          else next.delete(id);
        }
        return next;
      }),
    [onSelect],
  );

  return (
    <div className={s.picker}>
      <div className={s.toolbar}>
        <SearchBox className={s.search} value={query} placeholder={words.search} onChange={setQuery} />
        <label className={s.filter}>
          {words.editedOnly}
          <Switch checked={editedOnly} onChange={setEditedOnly} label={words.editedOnly} />
        </label>
        <Button size="sm" onClick={() => apply(listed.map((v) => v.id), true)}>
          {t("全选")}
        </Button>
        <Button size="sm" disabled={!selected.size} onClick={() => onSelect(new Set())}>
          {t("全不选")}
        </Button>
      </div>
      <VehicleGrid
        listRef={listRef}
        classes={catalog.classes}
        list={listed}
        classOf={(v) => v.class}
        expanded={!!q || editedOnly || catalog.classes.length === 1}
        openGroups={openGroups}
        onToggleGroup={(id) => setOpenGroups((g) => ({ ...g, [id]: !g[id] }))}
        selected={selected}
        onApply={apply}
        marked={(v) => !!edits[v.id]}
        note={words.note}
        empty={words.noMatch}
      />
      <p className={s.foot}>{words.hint}</p>
    </div>
  );
}

interface DetailProps {
  catalog: HandlingCatalog;
  edits: Edits;
  words: Wording;
  selected: Set<string>;
  onEdit(edits: Edits): void;
}

function Detail({ catalog, edits, words, selected, onEdit }: DetailProps) {
  const [resets, setResets] = useState(0);
  const [stockOnly, setStockOnly] = useState(false);
  const vehicles = useMemo(() => catalog.vehicles.filter((v) => selected.has(v.id)), [catalog, selected]);
  if (!vehicles.length) return <div className={`${s.detail} ${s.blank}`}>{words.pick}</div>;

  const only = vehicles.length === 1 ? vehicles[0] : null;
  const shared = only && words.shared(only);
  const restore = () => {
    onEdit(without(edits, selected));
    setResets(resets + 1);
  };
  return (
    <div className={s.detail}>
      <header className={s.head}>
        <div>
          <h3>{only ? text(only.name) || only.id : words.selected(vehicles.length)}</h3>
          <small>{only ? [text(only.make), only.id].filter(Boolean).join(" · ") : words.applies}</small>
        </div>
        <div className={s.actions}>
          <Button size="sm" onClick={() => setStockOnly(!stockOnly)}>
            {stockOnly ? t("返回编辑") : t("查看原始数值")}
          </Button>
          <Button size="sm" disabled={!vehicles.some((v) => edits[v.id])} onClick={restore}>
            {t("全部恢复原版")}
          </Button>
        </div>
      </header>
      {shared && <p className={s.shared}>{shared}</p>}
      {stockOnly ? (
        <StockTable catalog={catalog} vehicles={vehicles} />
      ) : (
        // The rows keep what is being typed, so a new selection or a restore starts them afresh.
        <HandlingEditor
          key={`${resets}:${[...selected].join()}`}
          catalog={catalog}
          vehicles={vehicles}
          edits={edits}
          words={words}
          onEdit={onEdit}
        />
      )}
    </div>
  );
}
