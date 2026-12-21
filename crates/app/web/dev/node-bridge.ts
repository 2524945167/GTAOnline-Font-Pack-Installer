import http from "node:http";
import type { Plugin } from "vite";

// Maps the new `/api/call/<name>` protocol onto the frozen Node dev server's REST routes.
const ROUTES: Record<string, string> = {
  assoc: "/api/assoc",
  font_custom_catalog: "/api/font-custom/catalog",
  font_custom_glyphs: "/api/font-custom/glyphs",
  font_custom_import: "/api/font-custom/import",
  font_custom_plan: "/api/font-custom/plan",
  font_custom_remove: "/api/font-custom/remove",
  glyphs: "/api/glyphs",
  install: "/api/install",
  job_clear: "/api/job/clear",
  kit_discard: "/api/kit/discard",
  kit_import: "/api/kit/import",
  kit_open: "/api/kit/open",
  kit_pick: "/api/kit/pick",
  pick_game: "/api/pick-game",
  restore: "/api/restore",
  reveal: "/api/reveal",
  settings: "/api/settings",
  state: "/api/state",
  update: "/api/update",
  update_run: "/api/update/check",
  update_page: "/api/update/page",
  vehicle_appearance: "/api/vehicle-appearance",
  vehicles: "/api/vehicles",
};
const GET = new Set(["state", "update", "vehicles", "vehicle_appearance", "font_custom_catalog"]);

export function nodeBridge(port: number): Plugin {
  const forward = (req: http.IncomingMessage, res: http.ServerResponse, method: string, path: string) => {
    const headers = { ...req.headers, host: `127.0.0.1:${port}`, "x-token": "dev" };
    delete headers.origin;
    delete headers.referer;
    if (method === "GET") delete headers["content-length"];
    const out = http.request({ host: "127.0.0.1", port, path, method, headers }, (r) => {
      res.writeHead(r.statusCode ?? 502, r.headers);
      r.pipe(res);
    });
    out.on("error", (e) => {
      res.writeHead(502, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: e.message }));
    });
    if (method === "GET") out.end();
    else req.pipe(out);
  };
  return {
    name: "node-bridge",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const url = req.url ?? "";
        if (url.startsWith("/api/events")) return forward(req, res, "GET", "/api/events?t=dev");
        if (url.startsWith("/api/upload")) return forward(req, res, "POST", "/api/kit/upload");
        const name = url.match(/^\/api\/call\/([a-z_]+)/)?.[1];
        if (!name) return next();
        const route = ROUTES[name];
        if (!route) {
          res.writeHead(404, { "content-type": "application/json" });
          return res.end(JSON.stringify({ error: `未知命令：${name}` }));
        }
        forward(req, res, GET.has(name) ? "GET" : "POST", route);
      });
    },
  };
}
