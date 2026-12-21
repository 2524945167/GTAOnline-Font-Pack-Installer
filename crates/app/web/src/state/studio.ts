import { create } from "zustand";
import { type KitJson, type OpInfo, studio, type StudioKitInfo, type TestResult } from "../api/studio";
import { useStore } from "./store";

interface StudioStore {
  catalog: OpInfo[];
  kits: StudioKitInfo[];
  id: string | null;
  draft: KitJson | null;
  files: { path: string; size: number }[];
  dirty: boolean;
  problems: string[];
  test: TestResult | null;
  busy: string | null;
  load(): Promise<void>;
  open(id: string): Promise<void>;
  create(id: string, name: string): Promise<void>;
  change(fn: (kit: KitJson) => KitJson): void;
  save(): Promise<void>;
  remove(): Promise<void>;
  refreshFiles(): Promise<void>;
  runTest(): Promise<void>;
}

const fail = (e: Error) => useStore.getState().notify(e.message);

/** Runs a backend step with a busy label; errors go to the toast. */
async function step<T>(label: string, run: () => Promise<T>): Promise<T | undefined> {
  useStudio.setState({ busy: label });
  try {
    return await run();
  } catch (e) {
    fail(e as Error);
  } finally {
    useStudio.setState({ busy: null });
  }
}

export const useStudio = create<StudioStore>((set, get) => ({
  catalog: [],
  kits: [],
  id: null,
  draft: null,
  files: [],
  dirty: false,
  problems: [],
  test: null,
  busy: null,
  load: async () => {
    const [catalog, kits] = await Promise.all([studio.catalog(), studio.list()]).catch((e) => {
      fail(e);
      return [[], []] as [OpInfo[], StudioKitInfo[]];
    });
    set({ catalog, kits });
  },
  open: async (id) => {
    const r = await step("open", () => studio.get(id));
    if (r) set({ id, draft: r.kit, files: r.files, dirty: false, problems: [], test: null });
  },
  create: async (id, name) => {
    const kit = await step("create", () => studio.create(id, name));
    if (!kit) return;
    set({ kits: await studio.list() });
    await get().open(id);
  },
  change: (fn) => {
    const { draft } = get();
    if (draft) set({ draft: fn(draft), dirty: true });
  },
  save: async () => {
    const { id, draft } = get();
    if (!id || !draft) return;
    const r = await step("save", () => studio.save(id, draft));
    if (r) set({ dirty: false, problems: r.problems, kits: await studio.list() });
  },
  remove: async () => {
    const { id } = get();
    if (!id || !(await step("delete", () => studio.remove(id)))) return;
    set({ id: null, draft: null, files: [], kits: await studio.list() });
  },
  refreshFiles: async () => {
    const { id } = get();
    if (!id) return;
    const r = await studio.get(id).catch(fail);
    if (r) set({ files: r.files });
  },
  runTest: async () => {
    const { id, dirty } = get();
    if (!id) return;
    if (dirty) await get().save();
    const r = await step("test", () => studio.test(id, useStore.getState().params));
    if (r) set({ test: r });
  },
}));
