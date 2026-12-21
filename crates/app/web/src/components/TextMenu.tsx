import { useCallback, useEffect, useState } from "react";
import { t } from "../i18n";
import { textField } from "../theme/actLikeApp";
import { ContextMenu, type MenuItem } from "./ContextMenu";

interface Open {
  x: number;
  y: number;
  items: MenuItem[];
}

const copy = (disabled: boolean): MenuItem => ({ label: t("复制"), keys: "Ctrl+C", disabled, run: () => document.execCommand("copy") });

function fieldItems(field: HTMLInputElement | HTMLTextAreaElement): MenuItem[] {
  const none = field.selectionStart === field.selectionEnd;
  const fixed = field.readOnly;
  // execCommand keeps Ctrl+Z working and reports the change to React.
  const paste = async () => {
    const text = await navigator.clipboard.readText();
    field.focus();
    document.execCommand("insertText", false, text);
  };
  return [
    { label: t("剪切"), keys: "Ctrl+X", disabled: none || fixed, run: () => document.execCommand("cut") },
    copy(none),
    { label: t("粘贴"), keys: "Ctrl+V", disabled: fixed, run: () => void paste().catch(() => {}) },
    { label: t("全选"), keys: "Ctrl+A", disabled: !field.value, run: () => field.select() },
  ];
}

const selectable = (el: Element | null) => !!el && getComputedStyle(el).userSelect === "text";

/** The outermost selectable element around `el`. */
function textBlock(el: Element): Element | null {
  if (!selectable(el)) return null;
  while (selectable(el.parentElement)) el = el.parentElement!;
  return el;
}

/** Replaces the browser's right-click menu: one for text, nothing elsewhere. */
export function TextMenu() {
  const [menu, setMenu] = useState<Open | null>(null);
  const close = useCallback(() => setMenu(null), []);
  useEffect(() => {
    const show = (e: MouseEvent) => {
      if (e.defaultPrevented) return;
      e.preventDefault();
      const field = textField(e);
      const block = field ? null : textBlock(e.target as Element);
      if (field && !field.disabled) {
        field.focus();
        setMenu({ x: e.clientX, y: e.clientY, items: fieldItems(field) });
      } else if (block) {
        const selection = getSelection()!;
        const all = { label: t("全选"), run: () => selection.selectAllChildren(block) };
        setMenu({ x: e.clientX, y: e.clientY, items: [copy(selection.isCollapsed), all] });
      }
    };
    addEventListener("contextmenu", show);
    return () => removeEventListener("contextmenu", show);
  }, []);
  return menu && <ContextMenu {...menu} onClose={close} />;
}
