import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "frontend/src",
  fullyParallel: true,
  reporter: "line",
  use: { baseURL: "http://127.0.0.1:9310" },
  projects: [
    { name: "webkit", use: { ...devices["Desktop Safari"], viewport: { width: 1280, height: 800 } } },
    { name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 } } },
  ],
  webServer: { command: "bunx vite preview", url: "http://127.0.0.1:9310/", reuseExistingServer: true },
});
