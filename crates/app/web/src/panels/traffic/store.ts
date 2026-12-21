import { create } from "zustand";
import { api } from "../../api/commands";
import { useStore } from "../../state/store";
import { deleteCustomColorFromParams, replaceCustomColorInParams } from "./colorActions";
import { customColorsOf, findParamByType, newCustomColorId } from "./helpers";
import type { ColorSlot, CustomColor, TrafficSnapshot, VehicleAppearance, VehicleCatalog } from "./types";

export type TrafficView = "vehicles" | "appearance" | "colors";

interface TrafficStore {
  catalog: VehicleCatalog | null;
  appearance: VehicleAppearance | null;
  loadingCatalog: boolean;
  loadingAppearance: boolean;
  openParamId: string | null;
  view: TrafficView;
  vehicleId: string | null;
  scrollTop: number;
  query: string;
  openGroups: Record<string, boolean>;
  stack: TrafficSnapshot[];
  pendingDeleteColorId: string | null;
  pendingEditColorId: string | null;
  loadCatalog(): void;
  loadAppearance(): void;
  openVehicles(paramId: string): void;
  openAppearance(vehicleId: string, scrollTop: number): void;
  backToVehicles(): void;
  openColors(opts?: { deleteId?: string; addNew?: boolean }): void;
  backFromColors(): void;
  finish(): void;
  cancelLayer(): void;
  setQuery(q: string): void;
  toggleGroup(id: string): void;
  clearPendingColor(): void;
  deleteCustomColor(id: string): boolean;
  replaceCustomColor(id: string, replacement: ColorSlot): void;
}

let catalogPromise: Promise<void> | null = null;
let appearancePromise: Promise<void> | null = null;

function takeSnapshot(): TrafficSnapshot {
  const { params, dirty } = useStore.getState();
  const clean = Object.fromEntries(Object.entries(params).filter(([k]) => !k.startsWith("cc:")));
  return { params: structuredClone(clean), dirty };
}

function restoreSnapshot(snap: TrafficSnapshot | undefined) {
  if (!snap) return;
  useStore.setState((s) => ({
    params: structuredClone(snap.params),
    dirty: snap.dirty,
    rev: s.rev + 1,
  }));
}

function bumpMainStore() {
  useStore.setState((s) => ({ rev: s.rev + 1 }));
}

export const useTrafficStore = create<TrafficStore>((set, get) => ({
  catalog: null,
  appearance: null,
  loadingCatalog: false,
  loadingAppearance: false,
  openParamId: null,
  view: "vehicles",
  vehicleId: null,
  scrollTop: 0,
  query: "",
  openGroups: {},
  stack: [],
  pendingDeleteColorId: null,
  pendingEditColorId: null,

  loadCatalog: () => {
    if (get().catalog || catalogPromise) return;
    set({ loadingCatalog: true });
    catalogPromise = api
      .vehicles()
      .then(
        (res) => {
          set({ catalog: res as VehicleCatalog, loadingCatalog: false });
          bumpMainStore();
        },
        (e: Error) => {
          set({ loadingCatalog: false });
          useStore.getState().notify(e.message);
        },
      )
      .finally(() => {
        catalogPromise = null;
      });
  },

  loadAppearance: () => {
    if (get().appearance || appearancePromise) return;
    set({ loadingAppearance: true });
    appearancePromise = api
      .vehicleAppearance()
      .then(
        (res) => {
          set({ appearance: res as VehicleAppearance, loadingAppearance: false });
          bumpMainStore();
        },
        (e: Error) => {
          set({ loadingAppearance: false });
          useStore.getState().notify(e.message);
        },
      )
      .finally(() => {
        appearancePromise = null;
      });
  },

  openVehicles: (paramId) => {
    get().loadCatalog();
    set({
      openParamId: paramId,
      view: "vehicles",
      vehicleId: null,
      scrollTop: 0,
      query: "",
      stack: [takeSnapshot()],
      pendingDeleteColorId: null,
      pendingEditColorId: null,
    });
  },

  openAppearance: (vehicleId, scrollTop) => {
    get().loadAppearance();
    set((s) => ({
      view: "appearance",
      vehicleId,
      scrollTop,
      stack: [...s.stack, takeSnapshot()],
      pendingDeleteColorId: null,
      pendingEditColorId: null,
    }));
  },

  backToVehicles: () => {
    set((s) => ({
      view: "vehicles",
      vehicleId: null,
      stack: s.stack.slice(0, -1),
      pendingDeleteColorId: null,
      pendingEditColorId: null,
    }));
  },

  openColors: (opts) => {
    get().loadAppearance();
    get().loadCatalog();
    let editId: string | null = null;
    const snap = takeSnapshot();
    if (opts?.addNew) {
      const { st, params, setParam } = useStore.getState();
      const ccParam = findParamByType(st?.kits ?? [], "vehicleColors");
      if (ccParam) {
        const current = customColorsOf(params, ccParam);
        const typeId = get().appearance?.types?.[0]?.id ?? "normal";
        const id = newCustomColorId();
        editId = id;
        setParam(ccParam.id, [...current, { id, rgb: "#ffffff", type: typeId } satisfies CustomColor]);
      }
    }
    set((s) => ({
      view: "colors",
      stack: [...s.stack, snap],
      pendingDeleteColorId: opts?.deleteId ?? null,
      pendingEditColorId: editId,
    }));
  },

  backFromColors: () => {
    set((s) => ({
      view: s.vehicleId ? "appearance" : "vehicles",
      stack: s.stack.slice(0, -1),
      pendingDeleteColorId: null,
      pendingEditColorId: null,
    }));
  },

  finish: () => {
    set({
      openParamId: null,
      view: "vehicles",
      vehicleId: null,
      stack: [],
      pendingDeleteColorId: null,
      pendingEditColorId: null,
    });
  },

  cancelLayer: () => {
    const s = get();
    restoreSnapshot(s.stack[s.stack.length - 1]);
    const nextStack = s.stack.slice(0, -1);
    if (s.view === "colors") {
      set({
        view: s.vehicleId ? "appearance" : "vehicles",
        stack: nextStack,
        pendingDeleteColorId: null,
        pendingEditColorId: null,
      });
      return;
    }
    if (s.view === "appearance") {
      set({
        view: "vehicles",
        vehicleId: null,
        stack: nextStack,
        pendingDeleteColorId: null,
        pendingEditColorId: null,
      });
      return;
    }
    set({
      openParamId: null,
      view: "vehicles",
      vehicleId: null,
      stack: [],
      pendingDeleteColorId: null,
      pendingEditColorId: null,
    });
  },

  setQuery: (query) => set({ query }),

  toggleGroup: (id) =>
    set((s) => ({
      openGroups: { ...s.openGroups, [id]: !s.openGroups[id] },
    })),

  clearPendingColor: () => set({ pendingDeleteColorId: null, pendingEditColorId: null }),

  deleteCustomColor: (id) => deleteCustomColorFromParams(id, get().appearance, get().loadAppearance),

  replaceCustomColor: (id, replacement) => replaceCustomColorInParams(id, replacement, get().appearance),
}));
