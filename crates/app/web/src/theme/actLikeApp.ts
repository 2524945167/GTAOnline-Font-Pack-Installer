const TEXT_FIELD = "input:not([type=checkbox]), textarea";

/** The text field an event came from. */
export const textField = (e: Event) => (e.target as Element).closest<HTMLInputElement | HTMLTextAreaElement>(TEXT_FIELD);

/**
 * Reload, find, print, zoom, history and the like. The window also turns WebView2's shortcuts off,
 * but F5 still gets through there.
 */
const browserKey = (e: KeyboardEvent) =>
  /^F\d+$/.test(e.key)
    ? !e.altKey
    : e.altKey
      ? /^Arrow(Left|Right)$/.test(e.key) && !e.ctrlKey
      : e.ctrlKey && /^[^acvxyz ]$/i.test(e.key);

/** Turns off what a browser does by itself and a desktop window does not. */
export function actLikeApp() {
  addEventListener("dragstart", (e) => e.preventDefault());
  // A middle click starts auto-scrolling.
  addEventListener("mousedown", (e) => e.button === 1 && e.preventDefault());
  addEventListener("wheel", (e) => e.ctrlKey && e.preventDefault(), { passive: false });
  addEventListener("keydown", (e) => {
    const selectsPage = e.ctrlKey && e.key.toLowerCase() === "a" && !textField(e);
    if (selectsPage || browserKey(e)) e.preventDefault();
  });
  addEventListener("focusin", (e) => textField(e)?.setAttribute("autocomplete", "off"));
}
