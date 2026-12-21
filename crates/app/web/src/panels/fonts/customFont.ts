// Custom font state: the catalog, imported fonts, preview glyphs and the size plan.
// The backend runs one custom-font task at a time, so every call goes through one queue:
// imports and removals first, previews next, the size plan last; a busy backend is retried.

import { create } from "zustand";
import { transport } from "../../api/transport";
import type { Localized } from "../../api/types";
import { useStore } from "../../state/store";
import type { GlyphSet } from "./GlyphLine";

export interface Position {
  id: string;
  name: Localized;
  sources?: string[];
  legacyIds?: string[];
}
export interface FontInfo {
  fontId: string;
  name: string;
  type?: string;
  coverage?: { lang: string; missing?: string[] }[];
}
interface Catalog {
  positions: Position[];
  sources: { id: string; name: Localized }[];
  availability?: Record<string, boolean>;
  fonts?: FontInfo[];
}
export interface Choice {
  source: string;
  fontId?: string;
}
export interface Recipe {
  schemaVersion: number;
  positions: Record<string, Choice>;
}
export interface Preview extends GlyphSet {
  missing: string[];
  glyphSources: Record<string, string>;
}
type Plan = { run: true } | { files: number; bytes: number } | { err: string };

export const LANGS: [string, string][] = [
  ["chinesesimp", "简体"],
  ["chinese", "繁體"],
  ["efigs", "English"],
  ["japanese", "日本語"],
  ["korean", "한국어"],
];
const SAMPLE: Record<string, string | string[]> = {
  hud_places: ["洛圣都国际机场 · 灵蛇", "洛聖都國際機場 · 靈蛇", "Los Santos International Airport · Adder", "ロスサントス国際空港 · アダー", "로스 산토스 국제공항 · 애더"],
  general_ui: [
    "按 E 进入载具。迈克尔：你到底想干什么？",
    "按 E 進入載具。麥可：你到底想幹什麼？",
    "Press E to enter the vehicle. Michael: What do you want?",
    "E を押して乗り物に乗る。マイケル：何が望みだ？",
    "E를 눌러 차량에 탑승하세요. 마이클: 원하는 게 뭐야?",
  ],
  condensed: ["战局玩家 Player_01 · 128", "戰局玩家 Player_01 · 128", "Session Players Player_01 · 128", "セッションのプレイヤー Player_01 · 128", "세션 플레이어 Player_01 · 128"],
  cash: ["$1,234,567 任务失败", "$1,234,567 任務失敗", "$1,234,567 MISSION FAILED", "$1,234,567 ミッション失敗", "$1,234,567 임무 실패"],
  timer: "03:59.84",
};
export const sampleText = (position: string, lang: string) => {
  const s = SAMPLE[position] ?? SAMPLE.general_ui;
  return typeof s === "string" ? s : s[Math.max(0, LANGS.findIndex(([l]) => l === lang))];
};

type Kind = "x" | "g" | "p";
interface Task {
  kind: Kind;
  name: string;
  body: unknown;
  done(v: unknown): void;
  fail(e: Error): void;
}
const queue: Task[] = [];
let running = false;
const BUSY = /Another custom font or installation task is running/;

async function pump() {
  if (running) return;
  const task = queue.find((t) => t.kind === "x") ?? queue.find((t) => t.kind === "g") ?? queue.find((t) => t.kind === "p");
  if (!task) return;
  queue.splice(queue.indexOf(task), 1);
  running = true;
  for (let n = 0; ; n++) {
    try {
      task.done(await transport.call(task.name, task.body));
      break;
    } catch (e) {
      if (!BUSY.test((e as Error).message) || n >= 40) {
        task.fail(e as Error);
        break;
      }
      await new Promise((r) => setTimeout(r, Math.min(3000, 300 + n * 150)));
    }
  }
  running = false;
  pump();
}

function enqueue<T>(kind: Kind, name: string, body: unknown = {}): Promise<T> {
  if (kind === "p") queue.splice(0, queue.length, ...queue.filter((t) => t.kind !== "p"));
  return new Promise<T>((done, fail) => {
    queue.push({ kind, name, body, done: done as (v: unknown) => void, fail });
    pump();
  });
}

interface FontStore {
  catalog: Catalog | null;
  fonts: Map<string, FontInfo>;
  lang: string;
  previews: Map<string, Preview | { err: string } | "loading">;
  plan: Plan | null;
  planKey: string;
  load(): void;
  preview(key: string, body: Record<string, unknown>): void;
  runPlan(body: Record<string, unknown>): void;
  importFont(): Promise<FontInfo | null>;
  removeFont(id: string): Promise<void>;
}

export const useFonts = create<FontStore>((set, get) => ({
  catalog: null,
  fonts: new Map(),
  lang: { zh_CN: "chinesesimp", en: "efigs", jp: "japanese", ko: "korean" }[useStore.getState().st?.language ?? "zh_CN"] ?? "chinesesimp",
  previews: new Map(),
  plan: null,
  planKey: "",
  load: () => {
    if (get().catalog) return;
    transport.call<Catalog>("font_custom_catalog").then(
      (c) => set({ catalog: c, fonts: new Map((c.fonts ?? []).map((f) => [f.fontId, f])) }),
      (e: Error) => useStore.getState().notify(e.message),
    );
  },
  preview: (key, body) => {
    if (get().previews.has(key)) return;
    set({ previews: new Map(get().previews).set(key, "loading") });
    enqueue<Preview>("g", "font_custom_glyphs", body).then(
      (r) => set({ previews: new Map(get().previews).set(key, r) }),
      (e: Error) => set({ previews: new Map(get().previews).set(key, { err: e.message }) }),
    );
  },
  runPlan: (body) => {
    const key = JSON.stringify(body);
    set({ plan: { run: true }, planKey: key });
    enqueue<{ files?: unknown[]; bytes?: number }>("p", "font_custom_plan", body).then(
      (r) => get().planKey === key && set({ plan: { files: r.files?.length ?? 0, bytes: r.bytes ?? 0 } }),
      (e: Error) => get().planKey === key && set({ plan: { err: e.message } }),
    );
  },
  importFont: async () => {
    const r = await enqueue<FontInfo & { cancelled?: boolean }>("x", "font_custom_import");
    if (r.cancelled) return null;
    set({ fonts: new Map(get().fonts).set(r.fontId, r) });
    return r;
  },
  removeFont: async (id) => {
    await enqueue("x", "font_custom_remove", { fontId: id });
    const fonts = new Map(get().fonts);
    fonts.delete(id);
    set({ fonts });
  },
}));

/** Recipes saved before 1.2.5 keep one entry per old position; each group takes its first non-vanilla choice. */
export function normalize(r: Recipe, cat: Catalog | null): Recipe {
  if (!cat || Object.keys(r.positions ?? {}).every((k) => cat.positions.some((p) => p.id === k))) return r;
  return {
    ...r,
    positions: Object.fromEntries(
      cat.positions.flatMap((p) => {
        const c = [p.id, ...(p.legacyIds ?? [])].map((k) => r.positions[k]).find((c) => c && c.source !== "vanilla");
        return c ? [[p.id, c]] : [];
      }),
    ),
  };
}
