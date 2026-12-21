import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { nodeBridge } from "./dev/node-bridge.ts";

// Dev backend: `rust.exe --serve 5174` by default; BACKEND=node bridges to the frozen Node dev server.
const rustPort = Number(process.env.RUST_PORT ?? 5174);

export default defineConfig({
  plugins: [react(), ...(process.env.BACKEND === "node" ? [nodeBridge(8811)] : [])],
  server: {
    port: 5173,
    strictPort: true,
    proxy: process.env.BACKEND === "node" ? undefined : { "/api": `http://127.0.0.1:${rustPort}` },
  },
  build: { outDir: "dist", emptyOutDir: true, chunkSizeWarningLimit: 1500 },
});
