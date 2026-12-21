import {
  Box,
  Car,
  Gamepad2,
  Layers,
  type LucideIcon,
  Palette,
  SlidersHorizontal,
  Sun,
  Type,
} from "lucide-react";

// features.json pages name an icon; these are the ones it uses.
const PAGE_ICONS: Record<string, LucideIcon> = {
  type: Type,
  fonts: Type,
  visual: Sun,
  sun: Sun,
  materials: Layers,
  cube: Layers,
  traffic: Car,
  car: Car,
  play: Gamepad2,
  pad: Gamepad2,
  interface: SlidersHorizontal,
  sliders: SlidersHorizontal,
  palette: Palette,
};

export const pageIcon = (id: string, icon?: string): LucideIcon => PAGE_ICONS[icon ?? ""] ?? PAGE_ICONS[id] ?? Box;
