export type Rgb = [number, number, number];

export const hex = (v: number[]) => "#" + v.slice(0, 3).map((x) => Math.round(x).toString(16).padStart(2, "0")).join("").toUpperCase();

export const rgba = ([r, g, b, a = 255]: number[]) => `rgba(${r}, ${g}, ${b}, ${(a / 255).toFixed(3)})`;

export const parseHex = (s: string): Rgb | null => {
  const m = s.trim().replace(/^#/, "").match(/^([0-9a-f]{6})$/i);
  if (!m) return null;
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};

export const rgbToHsv = ([r, g, b]: number[]): [number, number, number] => {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  const h = !d ? 0 : max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h * 60, max ? d / max : 0, max];
};

export const hsvToRgb = (h: number, s: number, v: number): Rgb =>
  [5, 3, 1].map((n) => {
    const k = (n + h / 60) % 6;
    return Math.round((v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255);
  }) as Rgb;

export const PRESETS: [string, Rgb][] = [
  ["红", [229, 72, 77]],
  ["橙", [247, 107, 21]],
  ["金", [240, 190, 70]],
  ["绿", [48, 164, 108]],
  ["天蓝", [0, 144, 255]],
  ["线上蓝", [45, 110, 185]],
  ["靛蓝", [91, 91, 214]],
  ["紫", [142, 78, 198]],
  ["粉", [233, 61, 130]],
  ["白", [236, 236, 236]],
];
