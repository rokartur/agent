import { defineConfig, devices } from "@playwright/test";

// The paired device's end-to-end tests: the built `dist/` (mobile.html) served by e2e/mobile-host.ts, a fake
// computer on a random port, in headless Chromium as a phone. Each test has its own browser context and host.
export default defineConfig({
  testDir: ".",
  testMatch: "mobile*.e2e.ts",
  workers: 1,
  timeout: 60_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  outputDir: "../test-results/mobile",
  projects: [{ name: "mobile" }],
  use: {
    ...devices["Pixel 7"],
    headless: true,
    serviceWorkers: "allow",
    trace: "retain-on-failure",
    // A Chromium already on the machine, when Playwright's own revision is not installed there.
    launchOptions: process.env.MOBILE_E2E_CHROMIUM ? { executablePath: process.env.MOBILE_E2E_CHROMIUM } : {},
  },
});
