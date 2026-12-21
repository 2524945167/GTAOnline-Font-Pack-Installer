// Vehicle handling changes: which numbers the selected vehicles share and what an edit turns them into.

import type { Localized } from "../../api/types";
import { t } from "../../i18n";
import type { VehicleClass, VehicleEntry } from "../traffic/types";

export interface HandlingField {
  id: string;
  group: string;
  name: string;
  /** Which number of a vector it is. */
  axis?: string;
  tip?: string;
  whole?: boolean;
  /** A switch of the installer itself; the game files have no such number. */
  only?: string[];
  common?: boolean;
  /** On/off instead of a number: on is `{ set: 1 }`. */
  switch?: boolean;
  min: number;
  max: number;
  step: number;
}

/** A vehicle, or a weapon with the vehicles that mount it. */
export interface HandlingVehicle extends VehicleEntry {
  /** Original numbers in `columns` order; null where the vehicle has no such number. */
  values: (number | null)[];
  models: { id: string; name?: Localized }[];
}

export interface HandlingCatalog {
  groups: { id: string; name: string }[];
  fields: HandlingField[];
  columns: string[];
  classes: VehicleClass[];
  vehicles: HandlingVehicle[];
}

export type Mode = "mul" | "set";
export type Edit = { mul: number } | { set: number };
export type Edits = Record<string, Record<string, Edit>>;

export const MAX_FACTOR = 10;

export const modeOf = (e: Edit): Mode => ("mul" in e ? "mul" : "set");
export const amountOf = (e: Edit) => ("mul" in e ? e.mul : e.set);

/** Mirrors `StatField::apply` in the engine. */
export function applyEdit(field: HandlingField, edit: Edit | undefined, old: number): number {
  if (!edit) return old;
  const value = Math.min(field.max, Math.max(field.min, "mul" in edit ? old * edit.mul : edit.set));
  return field.whole ? Math.round(value) : value;
}

export const fieldName = (field: HandlingField) => [t(field.name), field.axis].filter(Boolean).join(" ");

/** Seven digits, the precision the game keeps. */
export const formatNumber = (v: number) =>
  Number(v.toPrecision(7)).toLocaleString("en", { maximumFractionDigits: 9, useGrouping: false });

export function formatRange(values: number[]): string {
  const lo = formatNumber(Math.min(...values));
  const hi = formatNumber(Math.max(...values));
  return lo === hi ? lo : `${lo} – ${hi}`;
}

/** One field across the selected vehicles. */
export interface FieldState {
  field: HandlingField;
  stock: number[];
  result: number[];
  /** The edit every one of them shares; null when they differ, undefined when none is edited. */
  edit: Edit | null | undefined;
  edited: number;
}

/** The fields every selected vehicle has; one that works on only some of them is left out. */
export function fieldStates(catalog: HandlingCatalog, vehicles: HandlingVehicle[], edits: Edits): FieldState[] {
  return catalog.fields.flatMap((field) => {
    const column = catalog.columns.indexOf(field.id);
    const stock = vehicles.map((v) => v.values[column]).filter((v) => v != null);
    if (stock.length < vehicles.length) return [];
    const own = vehicles.map((v) => edits[v.id]?.[field.id]);
    const same = own.every((e) => JSON.stringify(e) === JSON.stringify(own[0]));
    return {
      field,
      stock,
      result: stock.map((old, i) => applyEdit(field, own[i], old)),
      edit: same ? own[0] : null,
      edited: own.filter(Boolean).length,
    };
  });
}

/** Sets one field on `ids`, or restores it when `edit` is undefined; unedited vehicles drop out. */
export function withEdit(edits: Edits, ids: string[], fieldId: string, edit: Edit | undefined): Edits {
  const next = { ...edits };
  for (const id of ids) {
    const own = { ...next[id] };
    if (edit) own[fieldId] = edit;
    else delete own[fieldId];
    if (Object.keys(own).length) next[id] = own;
    else delete next[id];
  }
  return next;
}

export function without(edits: Edits, ids: Iterable<string>): Edits {
  const next = { ...edits };
  for (const id of ids) delete next[id];
  return next;
}
