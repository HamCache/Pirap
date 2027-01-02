import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";
import { defineConfig } from "vite";

const root = resolve(import.meta.dirname, "frontend");

const port = Number(process.env["PORT_LAB"] ?? 9310);

export default defineConfig({
  root,
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@lab": resolve(root, "src") } },
  preview: { host: "127.0.0.1", port, strictPort: true },
});
