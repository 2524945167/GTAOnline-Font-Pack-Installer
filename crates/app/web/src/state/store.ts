import { create } from "zustand";
import { api } from "../api/commands";
import { transport } from "../api/transport";
import type { AppState, Job, Pending, UpdateState } from "../api/types";
import { setLang } from "../i18n";
import { Selection } from "../model/selection";

export type Route = string; // "overview" | "page:<id>" | "mine" | "studio" | "settings" | "updates"

interface Toast {
  text: string;
  ok: boolean;
  at: number;
}

interface Store {
  st: AppState | null;
  fatal: string | null;
  model: Selection | null;
  rev: number;
  params: Record<string, unknown>;
  dirty: boolean;
  job: Job | null;
  pending: Pending | null;
  update: UpdateState | null;
  updatePostponed: boolean;
  route: Route;
  query: string;
  toast: Toast | null;
  go(route: Route): void;
  search(query: string): void;
  notify(text: string, ok?: boolean): void;
  edit(fn: (m: Selection) => void): void;
  setParam(id: string, value: unknown): void;
  runUpdate(): void;
}

/** A newer version was found; it may be waiting for the user or on its way in. */
export const updating = (u: UpdateState | null) =>
  !!u && (["available", "downloading", "ready", "applying", "restarting"].includes(u.state) || u.where === "download");

/** An optional update may be put off until it starts, and again when it fails. */
export const canPostpone = (u: UpdateState) => !u.required && (u.state === "available" || !!u.error);

/** Whether the update dialog has something to show. */
export const updateAsking = (u: UpdateState | null, postponed: boolean) =>
  !!u && updating(u) && !(postponed && canPostpone(u));

const installedOf = (s: AppState) => new Set(s.detected.status === "installer" ? s.detected.installed : []);

export const useStore = create<Store>((set, get) => ({
  st: null,
  fatal: null,
  model: null,
  rev: 0,
  params: {},
  dirty: false,
  job: null,
  pending: null,
  update: null,
  updatePostponed: false,
  route: "overview",
  query: "",
  toast: null,
  go: (route) => set({ route, query: "" }),
  search: (query) => set({ query }),
  notify: (text, ok = false) => set({ toast: { text, ok, at: Date.now() } }),
  runUpdate: () => {
    set({ updatePostponed: false });
    api.updateRun().catch((e: Error) => get().notify(e.message));
  },
  edit: (fn) => {
    const { model, rev } = get();
    if (!model) return;
    fn(model);
    set({ rev: rev + 1, dirty: true });
  },
  setParam: (id, value) => set((s) => ({ params: { ...s.params, [id]: value }, dirty: true })),
}));

/** Folds a fresh backend state in, keeping the player's unsaved choices (the old window's `apply`). */
function applyState(s: AppState) {
  const { st, model, dirty, params, rev, job } = useStore.getState();
  setLang(s.language);
  const fresh = !st || !dirty;
  let next: Selection;
  let nextParams = params;
  if (fresh) {
    next = new Selection(s.features, s.kits, s.selection, installedOf(s));
    nextParams = structuredClone(s.params ?? {});
  } else {
    const ids = new Set(s.kits.map((k) => k.id));
    next = new Selection(s.features, s.kits, [...model!.sel].filter((i) => ids.has(i)), installedOf(s));
    model!.choice.forEach((v, k) => next.choice.set(k, v));
    for (const g of new Set(s.kits.map((k) => k.exclusive).filter(Boolean)))
      if (!s.kits.some((k) => k.exclusive === g && next.sel.has(k.id)))
        next.sel.add((s.kits.find((k) => k.exclusive === g && k.default) ?? s.kits.find((k) => k.exclusive === g))!.id);
  }
  for (const k of s.kits) for (const p of k.params ?? []) if (!(p.id in nextParams)) nextParams = { ...nextParams, [p.id]: structuredClone(p.default) };
  if (s.features) {
    if (fresh) next.prime();
    else next.settle();
  }
  const keepJob = job && s.job && job.t0 === s.job.t0 ? { ...s.job, log: job.log, lastLog: job.lastLog } : s.job;
  useStore.setState({
    st: s,
    model: next,
    params: nextParams,
    rev: rev + 1,
    job: keepJob ?? (job?.status === "running" ? job : null),
    pending: s.pending,
  });
  if (s.notice) useStore.getState().notify(s.notice);
}

export async function connect() {
  const store = useStore;
  transport.listen((event, payload) => {
    switch (event) {
      case "state":
        return applyState(payload as AppState);
      case "fatal":
        return store.setState({ fatal: payload as string });
      case "job": {
        const j = payload as Job;
        const prev = store.getState().job;
        const same = prev?.t0 === j.t0;
        return store.setState({ job: { ...j, log: same ? prev!.log : [], lastLog: same ? prev!.lastLog : undefined } });
      }
      case "log": {
        const prev = store.getState().job;
        if (prev) store.setState({ job: { ...prev, log: [...(prev.log ?? []), payload as string], lastLog: payload as string } });
        return;
      }
      case "pending":
        return store.setState({ pending: payload as Pending | null });
      case "toast":
        return store.getState().notify(payload as string);
      case "update":
        return store.setState({ update: payload as UpdateState });
      case "focus":
        return window.focus();
      case "open-kit":
        return void api.kitOpen(payload as string).catch((e: Error) => store.getState().notify(e.message));
    }
  });
  try {
    applyState(await api.state());
  } catch (e) {
    store.setState({ fatal: (e as Error).message });
  }
  api.update().then((u) => store.setState({ update: u }), () => {});
}

/** Selection to send to `install`, with the colour-editor scratch entries left out. */
export function installRequest() {
  const { model, params } = useStore.getState();
  return {
    kits: [...(model?.sel ?? [])],
    params: Object.fromEntries(Object.entries(params).filter(([k]) => !k.startsWith("cc:"))),
  };
}
