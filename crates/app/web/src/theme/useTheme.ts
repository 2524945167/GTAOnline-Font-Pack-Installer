import { useState } from "react";
import { transport } from "../api/transport";

type Theme = "dark" | "light";
const KEY = "rust.theme";

export const initialTheme = (): Theme => (localStorage.getItem(KEY) === "light" ? "light" : "dark");

/** The window's own colour shows while it opens and at its edge while it is resized. */
export function applyTheme(theme: Theme) {
  const root = document.documentElement;
  root.dataset.theme = theme;
  transport.window?.setBackgroundColor(getComputedStyle(root).getPropertyValue("--bg-app").trim());
}

export function useTheme(): [Theme, (t: Theme) => void] {
  const [theme, setTheme] = useState(initialTheme);
  const change = (next: Theme) => {
    setTheme(next);
    applyTheme(next);
    localStorage.setItem(KEY, next);
  };
  return [theme, change];
}
