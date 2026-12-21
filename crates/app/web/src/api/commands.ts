import { transport } from "./transport";
import type { AppState, Lang, UpdateState } from "./types";

const call = transport.call;
type Ok = Record<string, never>;

export const api = {
  state: () => call<AppState>("state"),
  settings: (body: { language?: Lang | "auto"; verifyGameFiles?: boolean; redMode?: boolean }) => call<Ok>("settings", body),
  pickGame: () => call<{ cancelled?: boolean }>("pick_game"),
  install: (kits: string[], params: Record<string, unknown>) => call<Ok>("install", { kits, params }),
  restore: () => call<Ok>("restore"),
  jobClear: () => call<Ok>("job_clear"),
  kitUpload: (file: File) => transport.upload<unknown>(file),
  kitPick: () => call<unknown>("kit_pick"),
  kitOpen: (path: string) => call<unknown>("kit_open", { path }),
  kitImport: () => call<Ok>("kit_import"),
  kitImportInstall: (kits: string[], params: Record<string, unknown>) => call<Ok>("kit_import_install", { kits, params }),
  kitDiscard: () => call<Ok>("kit_discard"),
  reveal: (what: string) => call<Ok>("reveal", { what }),
  assoc: (on: boolean) => call<Ok>("assoc", { on }),
  glyphs: (body: { kit: string; file: string; face: string; text: string }) =>
    call<{ em: number; asc: number; desc: number; g: Record<string, [number, string] | null> }>("glyphs", body),
  update: () => call<UpdateState>("update"),
  updateRun: () => call<UpdateState>("update_run"),
  updatePage: () => call<Ok>("update_page"),
  vehicles: () => call<unknown>("vehicles"),
  vehicleAppearance: () => call<unknown>("vehicle_appearance"),
  vehicleHandling: () => call<unknown>("vehicle_handling"),
  weaponStats: () => call<unknown>("weapon_stats"),
  ammoStats: () => call<unknown>("ammo_stats"),
};
