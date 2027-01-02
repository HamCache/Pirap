import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";
import { defineConfig } from "vite";

const root = resolve(import.meta.dirname, "frontend");

export default defineConfig({
  root,
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@lab": resolve(root, "src") } },
  preview: { host: "127.0.0.1", port: 9310, strictPort: true },
});
