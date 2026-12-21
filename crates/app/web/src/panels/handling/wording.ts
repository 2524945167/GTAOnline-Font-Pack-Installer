// What the editor says about vehicles, weapons and ammo; the rest of it is the same for all.

import { t, text } from "../../i18n";
import type { HandlingVehicle } from "./model";

export interface Wording {
  unit: string;
  loading: string;
  search: string;
  editedOnly: string;
  noMatch: string;
  hint: string;
  pick: string;
  selected(count: number): string;
  applies: string;
  zeros(count: number): string;
  /** Next to the name on a card. */
  note(v: HandlingVehicle): string;
  /** Above the numbers when changing them affects more than the card says. */
  shared(v: HandlingVehicle): string;
}

export type StatKind = "vehicleHandling" | "weaponStats" | "ammoStats";

const SHOWN_VEHICLES = 3;

const mounted = (v: HandlingVehicle) => [...new Set(v.models.map((m) => text(m.name) || m.id))];

const weaponNote = (v: HandlingVehicle) => {
  const names = mounted(v);
  return names.slice(0, SHOWN_VEHICLES).join("、") + (names.length > SHOWN_VEHICLES ? "…" : "");
};

const ammoUsers = (v: HandlingVehicle) =>
  t("使用这种弹药的武器，上限会一起变：{0}", mounted(v).join("、"));

const WORDINGS: Record<StatKind, () => Wording> = {
  weaponStats: () => ({
    unit: t("件"),
    loading: t("正在读取武器列表…"),
    search: t("搜索武器名或载具名"),
    editedOnly: t("只看改过的武器"),
    noMatch: t("没有找到匹配的武器"),
    hint: t("按住拖动或 Shift 点击可以多选，带圆点的武器改过参数"),
    pick: t("在左边选一件或多件武器，再改它们的参数"),
    selected: (count) => t("已选 {0} 件武器", count),
    applies: t("改动会用到选中的每一件武器"),
    zeros: (count) => t("{0} 件的原值是 0，用倍率改不动，请用数值", count),
    note: weaponNote,
    shared: (v) => {
      if (!v.models.length) return "";
      return v.class === "ammo" ? t("这里只改携带上限，弹匣容量请选中武器来改。使用这种弹药的武器：{0}", mounted(v).join("、")) : t("装了这件武器的载具，会一起变：{0}", mounted(v).join("、"));
    },
  }),
  ammoStats: () => ({
    unit: t("种"),
    loading: t("正在读取子弹列表…"),
    search: t("搜索子弹或武器名"),
    editedOnly: t("只看改过的子弹"),
    noMatch: t("没有找到匹配的子弹"),
    hint: t("按住拖动或 Shift 点击可以多选，带圆点的子弹改过数量"),
    pick: t("在左边选一种或多种子弹，再改备弹数量"),
    selected: (count) => t("已选 {0} 种子弹", count),
    applies: t("改动会用到选中的每一种子弹"),
    zeros: () => "",
    note: weaponNote,
    shared: ammoUsers,
  }),
  vehicleHandling: () => ({
    unit: t("辆"),
    loading: t("正在读取车辆列表…"),
    search: t("搜索车名、厂商或型号"),
    editedOnly: t("只看改过的"),
    noMatch: t("没有找到匹配的车"),
    hint: t("按住拖动或 Shift 点击可以多选，带圆点的车改过参数"),
    pick: t("在左边选一辆或多辆车，再改它们的参数"),
    selected: (count) => t("已选 {0} 辆车", count),
    applies: t("改动会用到选中的每一辆车"),
    zeros: (count) => t("{0} 辆的原值是 0，用倍率改不动，请用数值", count),
    note: (v) => (v.models.length > 1 ? t("共 {0} 款", v.models.length) : ""),
    shared: (v) =>
      v.models.length > 1
        ? t("这些车共用一套参数，会一起变：{0}", v.models.map((m) => `${text(m.name) || m.id} (${m.id})`).join("、"))
        : "",
  }),
};

export const wording = (kind: StatKind): Wording => WORDINGS[kind]();
