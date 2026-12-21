// Component Studio commands (backend: crates/app/src/backend/studio.rs).

import type { RJSFSchema } from "@rjsf/utils";
import { transport } from "./transport";

const call = transport.call;

export interface OpInfo {
  name: string;
  phase: string;
  summary: string;
  schema: RJSFSchema;
  generator?: boolean;
}

export interface StudioKitInfo {
  id: string;
  name: string;
  updatedAt?: number;
  path?: string;
}

/** kit.json as written on disk; the studio edits it as plain JSON. */
export interface KitJson {
  id: string;
  name: string | Record<string, string>;
  desc?: string | Record<string, string>;
  version?: number;
  format?: number;
  group?: string;
  autoInstall?: boolean;
  placement?: { page: string; item?: string; as?: "switch" | "option" } | null;
  tags?: string[];
  params?: StudioParam[];
  config: Record<string, unknown>;
  [key: string]: unknown;
}

export interface StudioParam {
  id: string;
  label: string | Record<string, string>;
  type: "color" | "number" | "switch";
  default: unknown;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  alpha?: boolean;
  advanced?: boolean;
}

export interface GameFile {
  path: string;
  size: number;
  archive?: string;
}

export interface TestResult {
  problems: string[];
  notes: string[];
  changed: { path: string; kind: string }[];
  ms: number;
}

export const studio = {
  catalog: () => call<OpInfo[] | { ops: OpInfo[] }>("op_catalog").then((r) => (Array.isArray(r) ? r : r.ops)),
  list: () => call<StudioKitInfo[]>("studio_list"),
  create: (id: string, name: string) => call<KitJson>("studio_create", { id, name }),
  get: (id: string) => call<{ kit: KitJson; files: { path: string; size: number }[] }>("studio_get", { id }),
  save: (id: string, kit: KitJson) => call<{ problems: string[] }>("studio_save", { id, kit }),
  remove: (id: string) => call<object>("studio_delete", { id }),
  addFiles: (id: string, dir?: string) => call<{ added: string[] }>("studio_add_files", { id, dir }),
  removeFile: (id: string, path: string) => call<object>("studio_remove_file", { id, path }),
  search: (query: string, limit = 200) => call<GameFile[]>("game_search", { query, limit }),
  read: (path: string) => call<{ text?: string; size: number; binary: boolean }>("game_read", { path, maxBytes: 200_000 }),
  extract: (id: string, path: string, to?: string) => call<{ added: string }>("studio_extract", { id, path, to }),
  test: (id: string, params?: Record<string, unknown>) => call<TestResult>("studio_test", { id, params }),
  export: (id: string, autoInstall: boolean) => call<{ path: string }>("studio_export", { id, autoInstall }),
};
