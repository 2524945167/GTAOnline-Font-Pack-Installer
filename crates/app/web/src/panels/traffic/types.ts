import type { Localized } from "../../api/types";

export interface VehicleEntry {
  id: string;
  class: string;
  dispatchClass?: string;
  gameName?: string;
  name?: Localized;
  make?: Localized;
  pack?: string;
  missing?: boolean;
}

export interface VehicleClass {
  id: string;
  name: Localized;
}

export interface DispatchCatalog {
  classes: VehicleClass[];
  vehicles: VehicleEntry[];
  defaults?: string[];
  legacySelection?: {
    models?: string[];
    defaults?: string[];
    explicitToken?: string;
  };
}

export interface VehicleCatalog {
  classes: VehicleClass[];
  vehicles: VehicleEntry[];
  defaults?: string[];
  dispatch?: DispatchCatalog;
}

export interface PaletteColor {
  i: number;
  rgb: string;
  ramp?: string[];
  group: string;
  name?: Localized;
}

export interface PaletteGroupItem {
  i: number;
  name?: Localized;
  spec?: number;
}

export interface PaletteGroup {
  id: string;
  name: Localized;
  items: PaletteGroupItem[];
}

export interface ColorType {
  id: string;
  name: Localized;
}

export interface PlateEntry {
  id: number;
  name: Localized;
}

export type ColorSlot = number | string;
export type ColorSet = [ColorSlot, ColorSlot, ColorSlot, ColorSlot];

export interface VehicleAppearanceBase {
  colors?: ColorSet[];
  liveries?: number;
  liveryNames?: Localized[];
  plates?: number[];
  styleable?: boolean;
}

export interface VehicleAppearance {
  palette: PaletteColor[];
  groups?: PaletteGroup[];
  types?: ColorType[];
  plates: PlateEntry[];
  custom?: { base: number; max: number };
  vehicles: Record<string, VehicleAppearanceBase>;
}

export interface CustomColor {
  id: string;
  rgb: string;
  type: string;
}

export interface VehicleStyle {
  colors?: ColorSet[];
  liveries?: number[];
  plates?: number[];
}

export type StyleMap = Record<string, VehicleStyle>;

export interface TrafficSnapshot {
  params: Record<string, unknown>;
  dirty: boolean;
}

export interface CatalogView {
  list: VehicleEntry[];
  classes: VehicleClass[];
  key: (v: VehicleEntry) => string;
  disp: boolean;
}
