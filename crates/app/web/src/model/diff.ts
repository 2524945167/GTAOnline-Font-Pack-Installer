// What installing now would change against the current installation (the old window's diffItems).

import type { AppState, Kit, Param } from "../api/types";
import { t, text } from "../i18n";
import type { Selection } from "./selection";

export type DiffKind = "add" | "remove" | "update" | "param";
export interface DiffLine {
  kind: DiffKind;
  key: string;
  name: string;
  context: string;
  detail: string;
  page?: string;
}

const hex = (v: unknown) =>
  Array.isArray(v)
    ? "#" +
      v
        .slice(0, 3)
        .map((x) => Number(x).toString(16).padStart(2, "0"))
        .join("")
        .toUpperCase()
    : "";

/** The backend leaves the type out for colours. */
export const isColor = (p: Param) => !p.type || p.type === "color";

function paramEqual(p: Param, a: unknown, b: unknown) {
  const x = a ?? p.default;
  const y = b ?? p.default;
  if (isColor(p)) {
    const ca = x as number[];
    const cb = y as number[];
    return [0, 1, 2].every((i) => (+ca[i] || 0) === (+cb[i] || 0)) && (ca[3] ?? 255) === (cb[3] ?? 255);
  }
  if (typeof p.default === "object") return JSON.stringify(x) === JSON.stringify(y);
  return Number(x ?? 0) === Number(y ?? 0);
}

const showValue = (p: Param, v: unknown) =>
  isColor(p)
    ? hex(v)
    : p.type === "switch"
      ? Number(v)
        ? "●"
        : "○"
      : typeof v === "number"
        ? `${Number.isInteger(v) ? v : v.toFixed((p.step ?? 1) < 0.5 ? 2 : 1)}${p.unit ?? ""}`
        : Array.isArray(v)
          ? String(v.length)
          : typeof v === "object" && v
            ? String(Object.keys(v).length)
            : String(v ?? "");

/** Where a kit is controlled: the feature item (and option) that switches it, and its page. */
export function placeOf(m: Selection, id: string): { name: string; context: string; page?: string } {
  for (const page of m.features?.pages ?? [])
    for (const it of page.items) {
      if (!m.allKits(it).includes(id)) continue;
      const child = it.children?.find((c) => c.kits.includes(id));
      if (child) return { name: text(child.name), context: text(it.name), page: page.id };
      const option = it.options?.find((o) => (o.kitsBy ? Object.values(o.kitsBy.map).flat() : (o.kits ?? [])).includes(id));
      if (option) return { name: text(option.name), context: text(it.name), page: page.id };
      return { name: text(it.name), context: "", page: page.id };
    }
  return { name: m.kit(id)?.name ?? id, context: "", page: undefined };
}

function activeParams(chosen: Kit[], m: Selection) {
  const map = new Map<string, Param>();
  for (const k of chosen) for (const p of k.params ?? []) map.set(p.id, p);
  if (chosen.some((k) => k.id === "base-gta6" || k.id === "base-custom"))
    for (const p of m.kit("base")?.params ?? []) if (!map.has(p.id)) map.set(p.id, p);
  return [...map.values()];
}

/** The hidden kit that keeps red mode out of public sessions. */
export const SESSION_LOCK = "session-lock";

function lockLine(st: AppState, installed: Set<string>): DiffLine[] {
  const want = !!st.sessionLock;
  if (want === installed.has(SESSION_LOCK)) return [];
  return [{ kind: want ? "add" : "remove", key: SESSION_LOCK, name: t("战局锁"), context: t("红玩模式"), detail: "" }];
}

export function diff(st: AppState, m: Selection, params: Record<string, unknown>): DiffLine[] {
  const installed = new Set(st.detected.status === "installer" ? st.detected.installed : []);
  const versions = st.detected.versions ?? {};
  const chosen = m.kits.filter((k) => m.sel.has(k.id));
  const out: DiffLine[] = [];
  const seen = new Set<string>();
  const put = (kind: DiffKind, key: string, id: string, detail = "") => {
    const place = placeOf(m, id);
    const tag = kind + place.context + place.name;
    if (kind !== "param" && seen.has(tag)) return;
    seen.add(tag);
    out.push({ kind, key, detail, ...place });
  };
  for (const k of chosen) if (!installed.has(k.id)) put("add", k.id, k.id);
  for (const id of installed) if (!m.sel.has(id) && id !== SESSION_LOCK) put("remove", id, id);
  for (const k of chosen)
    if (installed.has(k.id) && k.version > (versions[k.id] ?? k.version)) put("update", `u:${k.id}`, k.id, `v${versions[k.id]} → v${k.version}`);
  if (st.detected.status === "installer") {
    const before = st.detected.params ?? st.params ?? {};
    for (const p of activeParams(chosen, m)) {
      if (paramEqual(p, params[p.id], before[p.id])) continue;
      const owner = chosen.find((k) => k.params?.some((x) => x.id === p.id))?.id ?? "base";
      const line = { ...placeOf(m, owner), name: p.label };
      out.push({
        kind: "param",
        key: `p:${p.id}`,
        detail: `${showValue(p, before[p.id] ?? p.default)} → ${showValue(p, params[p.id] ?? p.default)}`,
        ...line,
      });
    }
  }
  return [...out, ...lockLine(st, installed)];
}

/** Why installing is not possible right now, or null. */
export function blocker(st: AppState, running: boolean): string | null {
  const verify = st.verifyGameFiles !== false;
  if (!st.keys.ok) return "缺少密钥文件";
  if (!st.game.ok) return "请先选择游戏目录";
  if (st.game.exe === "bad" && verify) return "游戏版本不受支持";
  if (st.game.running && !st.test) return "请先关闭游戏";
  if (running) return "正在处理…";
  return null;
}
