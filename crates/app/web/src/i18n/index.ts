// UI text is written in Chinese and looked up by that text, the same scheme the old window used.
// catalog.json came from the old window; the other tables hold strings that are new in this one.

import type { Lang, Localized, UpdateState } from "../api/types";
import catalog from "./catalog.json";
import { extra } from "./extra";
import { handling } from "./handling";
import { ops } from "./ops";
import { studio } from "./studio";
import { traffic } from "./traffic";
import { weapons } from "./weapons";

const table: Record<string, string[]> = { ...(catalog as Record<string, string[]>), ...extra, ...traffic, ...handling, ...weapons, ...studio, ...ops };
const column: Record<Lang, number> = { zh_CN: -1, en: 0, jp: 1, ko: 2 };

let lang: Lang = "zh_CN";
export const setLang = (l: Lang) => {
  lang = l;
  document.documentElement.lang = { zh_CN: "zh-CN", en: "en", jp: "ja", ko: "ko" }[l];
};
export const currentLang = () => lang;

/** Translates a Chinese UI string; `{0}`, `{1}`… are filled from `args`. */
export function t(source: string, ...args: (string | number)[]): string {
  const i = column[lang];
  const text = i < 0 ? source : table[source]?.[i] || source;
  return args.reduce<string>((s, v, n) => s.replaceAll(`{${n}}`, String(v)), text);
}

/** Text that comes from kit.json or features.json: either a plain string or one per language. */
export const text = (v: Localized | undefined): string =>
  v == null ? "" : typeof v === "string" ? v : (v[lang] ?? v.zh_CN ?? v.en ?? "");

export const LANG_NAMES: Record<Lang, string> = { zh_CN: "中文（简体）", en: "English", jp: "日本語", ko: "한국어" };

/** Release notes in the current language. */
export function notesOf(notes?: UpdateState["notes"]): string[] {
  const list = notes?.[lang] ?? notes?.zh_CN ?? notes?.en ?? [];
  return (Array.isArray(list) ? list : [list]).filter(Boolean);
}
