// Starts the Vite dev server from any working directory: `node dev/start.mjs [node|rust]`.
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const root = fileURLToPath(new URL("..", import.meta.url));
if (process.argv[2] === "node") process.env.BACKEND = "node";
const server = await createServer({ root, configFile: `${root}/vite.config.ts` });
await server.listen();
server.printUrls();
