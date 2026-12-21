// The features.json selection rules, ported one-to-one from the old window (crates/app/ui/index.html).
// A Selection owns the chosen kit ids and the remembered option of each choice item.

import type { Features, Item, Kit, Option } from "../api/types";

/** Kits placed as an option of a choice item (`placement.as = "option"`) join that item's options. */
function withPlacedOptions(features: Features, kits: Kit[]): Features {
  const placed = kits.filter((k) => k.placement?.item && k.placement.as === "option");
  if (!placed.length) return features;
  const copy = structuredClone(features);
  for (const k of placed) {
    const item = copy.pages.find((p) => p.id === k.placement!.page)?.items.find((i) => i.id === k.placement!.item);
    if (item?.type === "choice") item.options!.push({ id: `kit:${k.id}`, name: k.name, kits: [k.id], tip: k.desc });
  }
  return copy;
}

const same = (a: Set<string>, b: Set<string>) => a.size === b.size && [...a].every((x) => b.has(x));
const optionKitsAll = (o?: Option) => (o?.kitsBy ? Object.values(o.kitsBy.map).flat() : (o?.kits ?? []));

export class Selection {
  sel: Set<string>;
  readonly choice = new Map<string, string | null>();
  private resolving = new Set<string>();
  private memory = new Map<string, { kits: string[]; choice: string | null | undefined }>();
  private readonly byId: Map<string, Kit>;
  readonly items: Item[];

  readonly features: Features | null;

  constructor(
    features: Features | null,
    readonly kits: Kit[],
    selected: Iterable<string>,
    readonly installed: Set<string>,
  ) {
    this.byId = new Map(kits.map((k) => [k.id, k]));
    this.features = features && withPlacedOptions(features, kits);
    this.items = this.features?.pages.flatMap((p) => p.items) ?? [];
    this.sel = new Set(selected);
  }

  kit = (id: string) => this.byId.get(id);
  item = (id: string) => this.items.find((i) => i.id === id);
  present = (ids: string[]) => ids.every((k) => this.byId.has(k));

  allKits = (it: Item): string[] =>
    it.kitsBy
      ? Object.values(it.kitsBy.map).flat()
      : it.children
        ? it.children.flatMap((c) => c.kits)
        : (it.kits ?? it.options?.flatMap(optionKitsAll) ?? []);

  optionKits = (o?: Option): string[] =>
    o?.kitsBy
      ? (o.kitsBy.map[String(this.value(this.item(o.kitsBy.of)))] ?? Object.values(o.kitsBy.map)[0] ?? [])
      : (o?.kits ?? []);

  kitsFor = (it: Item): string[] =>
    it.kitsBy
      ? (it.kitsBy.map[String(this.value(this.item(it.kitsBy.of)))] ?? Object.values(it.kitsBy.map)[0] ?? [])
      : it.children
        ? this.allKits(it)
        : (it.kits ?? []);

  active = (it?: Item): Option | undefined => {
    if (!it?.options || this.resolving.has(it.id)) return undefined;
    this.resolving.add(it.id);
    try {
      const remembered = it.options.find((o) => o.id === this.choice.get(it.id));
      const on = (ids: string[]) => ids.some((k) => this.sel.has(k));
      if (remembered && (!this.optionKits(remembered).length || on(this.optionKits(remembered)))) return remembered;
      const selected =
        it.options.find((o) => on(this.optionKits(o))) ?? it.options.find((o) => on(optionKitsAll(o)));
      return selected ?? (this.choice.get(it.id) === null ? undefined : it.options.find((o) => !this.optionKits(o).length));
    } finally {
      this.resolving.delete(it.id);
    }
  };

  value = (it?: Item): string | boolean | undefined =>
    !it ? undefined : it.type === "choice" ? this.active(it)?.id : this.allKits(it).some((k) => this.sel.has(k));

  private cond = (c: string) => {
    const at = c.indexOf("=");
    if (at < 1) return false;
    const f = this.item(c.slice(0, at));
    return !!f && String(this.value(f)) === c.slice(at + 1);
  };

  hidden = (it: { show?: string[]; hide?: string[] }) =>
    !!((it.show && !it.show.every(this.cond)) || (it.hide && it.hide.some(this.cond)));
  locked = (o: Option) => !!o.lock?.some(this.cond);
  optionPresent = (o: Option) =>
    !this.hidden(o) && this.present(this.optionKits(o)) && (!o.requiresKits || this.present(o.requiresKits));

  /** Items worth showing on a page: not hidden and with something to choose from. */
  shown = (items: Item[]) =>
    items.filter(
      (it) =>
        !this.hidden(it) &&
        !(it.type === "choice" && it.options!.filter(this.optionPresent).length < 2) &&
        !(it.type === "switch" && !this.present(this.kitsFor(it))) &&
        !(it.children && !it.children.some((c) => this.present(c.kits))),
    );

  /** Pages with something on them; without an authorization token some have nothing. */
  pages = () =>
    (this.features?.pages ?? []).filter(
      (p) => this.shown(p.items).length > 0 || this.kits.some((k) => k.placement?.page === p.id && !k.placement.item),
    );

  itemOn = (it: Item) =>
    it.type === "choice"
      ? this.optionKits(this.active(it)).length > 0
      : this.allKits(it).some((k) => this.sel.has(k));

  count = (items: Item[]): [number, number] => {
    let on = 0;
    let all = 0;
    for (const it of this.shown(items)) {
      if (it.type === "colors") {
        for (const c of it.children!.filter((c) => this.present(c.kits))) {
          all++;
          if (c.kits.some((k) => this.sel.has(k))) on++;
        }
      } else {
        all++;
        if (this.itemOn(it)) on++;
      }
    }
    return [on, all];
  };

  featured = () => new Set(this.items.flatMap(this.allKits));

  /** Kits features.json does not know: the imported and studio ones. */
  orphans = () => {
    const f = this.featured();
    return this.kits.filter((k) => !f.has(k.id) && !k.shell);
  };

  /** The built-in kits of each page, with the item that switches them. */
  places = () =>
    this.pages().map((page) => {
      const kits = new Map<string, { it: Item; kit: Kit }>();
      for (const it of page.items)
        for (const id of this.allKits(it)) {
          const kit = this.kit(id);
          if (kit && !kit.shell && !kits.has(id)) kits.set(id, { it, kit });
        }
      return { page, kits: [...kits.values()] };
    });

  setKits(drop: string[], add: string[]) {
    drop.forEach((k) => this.sel.delete(k));
    add.forEach((k) => this.sel.add(k));
    for (const a of add) {
      const g = this.kit(a)?.exclusive;
      if (g) for (const x of this.kits) if (x.exclusive === g && !add.includes(x.id)) this.sel.delete(x.id);
    }
    for (const a of add) {
      const ka = this.kit(a);
      for (const k of this.kits)
        if (this.sel.has(k.id) && k.id !== a && !add.includes(k.id) && (ka?.conflicts.includes(k.id) || k.conflicts.includes(a)))
          this.sel.delete(k.id);
    }
  }

  settle() {
    for (let n = 0; n < 4; n++) {
      let changed = false;
      for (const it of this.items) {
        if (this.hidden(it)) {
          for (const k of this.allKits(it)) if (this.sel.delete(k)) changed = true;
          continue;
        }
        if (it.type === "choice") {
          const ok = it.options!.filter(this.optionPresent);
          const a = this.active(it);
          if (!a || this.locked(a) || !ok.includes(a)) {
            const o =
              ok.find((o) => (o.id === "vanilla" || o.id === "normal") && !this.locked(o)) ?? ok.find((o) => !this.locked(o));
            const next = o?.id ?? null;
            const before = new Set(this.sel);
            const previous = this.choice.get(it.id);
            this.choice.set(it.id, next);
            this.setKits(this.allKits(it), this.optionKits(o));
            if (previous !== next || !same(before, this.sel)) changed = true;
          } else {
            this.choice.set(it.id, a.id);
            if (a.kitsBy && !this.optionKits(a).every((k) => this.sel.has(k))) {
              this.setKits(this.allKits(it), this.optionKits(a));
              changed = true;
            }
          }
        } else if (it.kitsBy && this.value(it)) {
          const w = this.kitsFor(it);
          if (!w.every((k) => this.sel.has(k))) {
            this.setKits(this.allKits(it), w);
            changed = true;
          }
        }
      }
      if (!changed) break;
    }
  }

  /** Drops kits no page shows unless installed, then settles; run on a fresh state. */
  prime() {
    const keep = new Set([...this.featured(), ...this.installed]);
    this.sel = new Set([...this.sel].filter((i) => keep.has(i)));
    this.choice.set("font-style", this.sel.has("base-gta6") ? "gta6" : "current");
    this.settle();
  }

  pick(id: string, optionId: string) {
    const it = this.item(id);
    const o = it?.options?.find((x) => x.id === optionId);
    if (!it || !o || this.hidden(it) || !this.optionPresent(o) || this.locked(o)) return;
    const visible = new Map(this.items.map((i) => [i.id, this.hidden(i)]));
    const kept = this.items
      .filter((i) => i !== it && (i.kitsBy || i.options?.some((x) => x.kitsBy)))
      .map((i) => [i, i.kitsBy ? this.value(i) : this.active(i)?.id] as const);
    for (const i of this.items)
      if ((i.show || i.hide) && !this.hidden(i))
        this.memory.set(i.id, {
          kits: this.allKits(i).filter((k) => this.sel.has(k)),
          choice: i.type === "choice" ? this.active(i)?.id : null,
        });
    this.choice.set(it.id, o.id);
    this.setKits(this.allKits(it), this.optionKits(o));
    for (const [i, was] of kept) {
      this.allKits(i).forEach((k) => this.sel.delete(k));
      if (this.hidden(i)) continue;
      if (i.kitsBy) {
        if (was && this.present(this.kitsFor(i))) this.setKits([], this.kitsFor(i));
      } else {
        const a = i.options!.find((x) => x.id === was);
        if (a && this.optionPresent(a) && !this.locked(a)) this.setKits([], this.optionKits(a));
      }
    }
    if (id === "font-style" && optionId === "gta6") {
      const fb = this.item("font-base");
      if (fb && !this.value(fb) && this.present(this.kitsFor(fb))) this.setKits(this.allKits(fb), this.kitsFor(fb));
    }
    this.settle();
    for (const i of this.items) {
      const saved = this.memory.get(i.id);
      if (i === it || !visible.get(i.id) || this.hidden(i) || !saved) continue;
      if (i.type === "choice") {
        const a = i.options!.find((o) => o.id === saved.choice);
        if (a && this.optionPresent(a) && !this.locked(a)) {
          this.choice.set(i.id, a.id);
          this.setKits(this.allKits(i), this.optionKits(a));
        }
      } else this.setKits(this.allKits(i), saved.kits.filter((k) => this.kit(k)));
    }
    this.settle();
  }

  flip(id: string, on: boolean) {
    const it = this.item(id);
    if (!it) return;
    this.setKits(this.allKits(it), on ? this.kitsFor(it) : []);
    this.settle();
  }

  flipChild(childId: string, on: boolean) {
    const c = this.items.flatMap((i) => i.children ?? []).find((x) => x.id === childId);
    if (!c) return;
    this.setKits(c.kits, on ? c.kits : []);
    this.settle();
  }

  /** Plain kit toggle for kits outside features.json (imported and studio kits). */
  toggleKit(id: string, on: boolean) {
    this.setKits([id], on ? [id] : []);
    this.settle();
  }
}
