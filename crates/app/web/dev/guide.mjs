// Renders the component guide to HTML for the release package: node dev/guide.mjs <output dir>
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { marked } from "marked";

const docs = join(import.meta.dirname, "../../../../docs");
const pages = [
  ["06-kit格式标准.md", "组件制作说明.html"],
  ["06a-操作参考.md", "操作参考.html"],
];
const css = `
:root { color-scheme: light dark; --line: light-dark(#d9dce3, #34373f); --soft: light-dark(#f3f4f7, #1e2026); }
body { max-width: 860px; margin: 40px auto; padding: 0 24px; font: 15px/1.7 "Segoe UI", "Microsoft YaHei", sans-serif; background: light-dark(#fff, #15161a); color: light-dark(#1d1f24, #e4e6eb); }
h1, h2, h3 { line-height: 1.3; } h2 { margin-top: 2.2em; padding-top: 1em; border-top: 1px solid var(--line); }
a { color: light-dark(#2f62d9, #7ea6ff); }
code { font: 13px Consolas, monospace; background: var(--soft); padding: 1px 5px; border-radius: 4px; overflow-wrap: anywhere; }
pre { background: var(--soft); padding: 14px 16px; border-radius: 8px; overflow-x: auto; } pre code { padding: 0; background: none; }
table { border-collapse: collapse; width: 100%; margin: 1em 0; } th, td { border: 1px solid var(--line); padding: 6px 10px; text-align: left; vertical-align: top; } th { background: var(--soft); }
nav { columns: 3; font-size: 13px; }
`;

const out = process.argv[2];
mkdirSync(out, { recursive: true });
for (const [source, target] of pages) {
  let md = readFileSync(join(docs, source), "utf8");
  // Links and names follow the files as they are called in the package.
  for (const [from, to] of pages) md = md.replaceAll(`](${from})`, `](${to})`).replaceAll(from.replace(".md", ""), to.replace(".html", ""));
  const title = md.match(/^# (.+)$/m)[1];
  const ids = [];
  const renderer = new marked.Renderer();
  renderer.heading = ({ tokens, depth, text }) => {
    if (depth === 2) ids.push(text);
    return `<h${depth} id="${text}">${marked.Parser.parseInline(tokens)}</h${depth}>\n`;
  };
  const body = marked.parse(md, { renderer });
  const nav = `<nav>${ids.map((id) => `<a href="#${encodeURIComponent(id)}">${id}</a>`).join("<br>")}</nav>`;
  const html = `<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>${title}</title><style>${css}</style>${body.replace("</h1>", `</h1>${nav}`)}</html>`;
  writeFileSync(join(out, target), html);
}
