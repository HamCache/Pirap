import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { defineConfig } from "vite";
import type { Plugin } from "vite";

const root = resolve(import.meta.dirname, "frontend");

const port = Number(process.env["PORT_LAB"] ?? 9310);

const BROWSER_TYPES = /^lib\.(?:dom|webworker|scripthost)/;

const DOC_COMMENTS = /\/\*[\s\S]*?\*\//g;

const dropBrowserTypes = (): Plugin => ({
  name: "drop-browser-types",
  load: {
    filter: { id: /features\/typescript\/lib\/lib\.js$/ },
    handler: async (id) => {
      const { libFileMap }: { libFileMap: Record<string, string> } = await import(pathToFileURL(id).href);
      const kept = Object.entries(libFileMap)
        .filter(([name]) => !BROWSER_TYPES.test(name))
        .map(([name, types]) => [name, types.replace(DOC_COMMENTS, "")]);

      return `export const libFileMap = ${JSON.stringify(Object.fromEntries(kept))};`;
    },
  },
});

const escapeWideLetters = (): Plugin => ({
  name: "escape-wide-letters",
  generateBundle: (_options, bundle) => {
    for (const file of Object.values(bundle)) {
      if (file.type !== "chunk") continue;
      file.code = file.code.replace(/[^\0-\x7f]/g, (letter) => `\\u${letter.charCodeAt(0).toString(16).padStart(4, "0")}`);
    }
  },
});

export default defineConfig({
  root,
  plugins: [react(), tailwindcss(), escapeWideLetters()],
  worker: { plugins: () => [dropBrowserTypes(), escapeWideLetters()] },
  resolve: { alias: { "@lab": resolve(root, "src") } },
  preview: { host: "127.0.0.1", port, strictPort: true },
});
