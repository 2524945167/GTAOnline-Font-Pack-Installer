// Shapes returned by the backend commands (see docs/04-前端命令契约.md).

export type Lang = "zh_CN" | "en" | "jp" | "ko";
export type Localized = string | Partial<Record<Lang, string>>;
export type Rgba = [number, number, number, number?];

export type ParamType =
  "number" | "switch" | "color" | "vehicles" | "vehicleStyles" | "vehicleColors" | "vehicleHandling" | "weaponStats" | "ammoStats" | "choices";

export interface Param {
  id: string;
  label: string;
  type?: ParamType;
  default: unknown;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  alpha?: boolean;
  advanced?: boolean;
  catalog?: string;
  appearance?: string;
  options?: { id: string; label: string }[];
}

export interface Placement {
  page: string;
  item?: string;
  as?: "switch" | "option";
}

export interface Kit {
  id: string;
  name: string;
  desc: string;
  version: number;
  group: string | null;
  order: number;
  required: boolean;
  external: boolean;
  exclusive: string | null;
  conflicts: string[];
  shell: boolean;
  default: boolean;
  params?: Param[];
  problem: string | null;
  size: number;
  autoInstall?: boolean;
  placement?: Placement | null;
  tags?: string[];
  custom?: boolean;
}

export interface KitsBy {
  of: string;
  map: Record<string, string[]>;
}

export interface Option {
  id: string;
  name: Localized;
  kits?: string[];
  kitsBy?: KitsBy;
  brand?: string;
  requiresKits?: string[];
  tip?: Localized;
  hide?: string[];
  show?: string[];
  lock?: string[];
  panel?: string;
  size?: string;
}

export interface Child {
  id: string;
  name: Localized;
  kits: string[];
  tip?: Localized;
  param?: string;
}

export type ItemType = "switch" | "choice" | "group" | "colors";

export interface Item {
  id: string;
  name: Localized;
  type: ItemType;
  tip?: Localized;
  kits?: string[];
  kitsBy?: KitsBy;
  options?: Option[];
  children?: Child[];
  panel?: string;
  hide?: string[];
  show?: string[];
  beta?: boolean;
}

export interface Page {
  id: string;
  name: Localized;
  icon?: string;
  color?: string;
  items: Item[];
}

export interface Features {
  version: number;
  pages: Page[];
}

export interface Detected {
  status: "installer" | "vanilla" | "modified" | "missing";
  source?: string;
  installed: string[];
  versions?: Record<string, number>;
  params?: Record<string, unknown>;
  by?: string;
  time?: string;
}

export interface Game {
  dir: string | null;
  ok: boolean;
  exe: "ok" | "bad" | string;
  running: boolean;
  steam?: string | null;
}

export interface JobStep {
  label: string;
  state: "run" | "done" | "error";
  pct?: number | null;
  ms?: number | null;
}

export interface Job {
  kind: "install" | "restore" | "import";
  status: "running" | "done" | "error";
  steps: JobStep[];
  notes: string[];
  message?: string;
  touched?: boolean;
  ms?: number;
  log?: string[];
  lastLog?: string;
  result?: unknown;
  t0?: number;
}

export interface Pending {
  name: string;
  desc: string;
  version: number;
  current: number | null;
  group: string | null;
  required: boolean;
  exclusive: string | null;
  size: number;
  files: number;
  file: string;
  minInstaller: string;
  problem: string | null;
  patch: boolean;
  autoInstall?: boolean;
}

export interface AppState {
  version: number;
  appVersion?: string;
  recode?: string;
  build: string;
  language: Lang;
  languageMode: "auto" | Lang;
  test: boolean;
  kitsDir: string;
  features: Features | null;
  featuresError: string | null;
  game: Game;
  keys: { ok: boolean };
  backup: Record<string, boolean>;
  backupCustom?: boolean;
  verifyGameFiles?: boolean;
  /** Id of the token in the installer folder. */
  license: string | null;
  /** Installed kits that need red mode or a token, while this installer has neither. */
  locked: string[];
  redMode?: boolean;
  /** The next install adds the session lock. */
  sessionLock?: boolean;
  detected: Detected;
  selection: string[];
  params: Record<string, unknown>;
  fontCustomInstalled: unknown;
  kits: Kit[];
  job: Job | null;
  pending: Pending | null;
  assoc: { available: boolean; on: boolean };
  notice: string | null;
}

export interface UpdateState {
  state: "idle" | "checking" | "available" | "downloading" | "ready" | "applying" | "restarting" | "none" | "error" | string;
  current: string;
  latest?: string;
  notes?: Partial<Record<Lang, string[] | string>>;
  date?: string;
  error?: string | null;
  /** Installs without asking; otherwise the user may put it off. */
  required?: boolean;
  /** The stage that failed. */
  where?: "check" | "download";
  /** False when the new version is in place but could not be started. */
  restart?: boolean;
  retrying?: boolean;
  progress?: { done: number; total: number; speed?: number };
}
