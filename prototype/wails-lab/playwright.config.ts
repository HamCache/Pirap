import { defineConfig, devices } from "@playwright/test";

const port = Number(process.env["PORT_LAB"] ?? 9310);
const url = `http://127.0.0.1:${port}`;

export default defineConfig({
  testDir: "frontend/src",
  fullyParallel: true,
  reporter: "line",
  use: { baseURL: url },
  projects: [
    { name: "webkit", use: { ...devices["Desktop Safari"], viewport: { width: 1280, height: 800 } } },
    { name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 } } },
  ],
  webServer: { command: "bunx vite build && bunx vite preview", url: `${url}/`, reuseExistingServer: false },
});
