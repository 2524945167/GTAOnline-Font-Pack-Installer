// One interface to the backend whatever hosts the page: Tauri IPC inside the window, HTTP + SSE in a browser.

import { t } from "../i18n";

export const EVENTS = ["state", "fatal", "job", "log", "pending", "toast", "update", "focus", "open-kit"] as const;
export type EventName = (typeof EVENTS)[number];
type Handler = (event: EventName, payload: unknown) => void;

export interface WindowControls {
  minimize(): void;
  toggleMaximize(): void;
  close(): void;
  startDragging(): void;
  setBackgroundColor(color: string): void;
}

export interface Transport {
  call<T>(name: string, body?: unknown): Promise<T>;
  upload<T>(file: File): Promise<T>;
  listen(handler: Handler): void;
  window: WindowControls | null;
}

interface TauriGlobal {
  core: { invoke<T>(cmd: string, args?: unknown, options?: { headers: Record<string, string> }): Promise<T> };
  event: { listen(name: string, fn: (e: { payload: unknown }) => void): Promise<unknown> };
  webviewWindow: { getCurrentWebviewWindow(): WindowControls };
}

const errorText = (e: unknown) =>
  typeof e === "string" ? e : e instanceof Error ? e.message : ((e as { error?: string })?.error ?? t("请求失败"));

function tauri(t: TauriGlobal): Transport {
  const invoke = async <T>(cmd: string, args?: unknown, options?: { headers: Record<string, string> }) => {
    try {
      return await t.core.invoke<T>(cmd, args, options);
    } catch (e) {
      throw new Error(errorText(e));
    }
  };
  return {
    call: (name, body) => invoke("call", { name, body: body ?? {} }),
    upload: async (file) =>
      invoke("kit_upload", new Uint8Array(await file.arrayBuffer()), {
        headers: { "x-file-name": encodeURIComponent(file.name) },
      }),
    listen: (handler) => EVENTS.forEach((name) => t.event.listen(name, (e) => handler(name, e.payload))),
    window: t.webviewWindow.getCurrentWebviewWindow(),
  };
}

function http(): Transport {
  const fromUrl = new URLSearchParams(location.search).get("token");
  if (fromUrl) {
    sessionStorage.setItem("rust.token", fromUrl);
    history.replaceState(null, "", location.pathname);
  }
  const token = fromUrl ?? sessionStorage.getItem("rust.token") ?? "";
  const send = async <T>(url: string, body: BodyInit, type: string, extra: Record<string, string> = {}) => {
    const res = await fetch(url, { method: "POST", headers: { "x-token": token, "content-type": type, ...extra }, body });
    const json = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(errorText(json));
    return json as T;
  };
  return {
    call: (name, body) => send(`/api/call/${name}`, JSON.stringify(body ?? {}), "application/json"),
    upload: (file) =>
      send("/api/upload", file, "application/octet-stream", { "x-file-name": encodeURIComponent(file.name) }),
    listen: (handler) => {
      const source = new EventSource(`/api/events?token=${encodeURIComponent(token)}`);
      EVENTS.forEach((name) =>
        source.addEventListener(name, (e) => handler(name, JSON.parse((e as MessageEvent<string>).data || "null"))),
      );
    },
    window: null,
  };
}

const global = (window as unknown as { __TAURI__?: TauriGlobal }).__TAURI__;
export const transport: Transport = global ? tauri(global) : http();
