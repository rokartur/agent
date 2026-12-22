import { defineConfig } from "@playwright/test";

// The settings page's own browser tests: SettingsPage as the workspace mounts it (e2e/settings-harness.ts), served by
// Vite's dev server from these sources, over a stubbed app, in headless Chromium on a profile of its own. They check
// what only a browser shows: the keyboard, Escape step by step, the narrow rail, the search and the row it lands on,
// the Labs warning and Broadcast mode's paint. The app suite (playwright.config.ts) matches `*.e2e.ts` and vitest
// `*.test.*` and `*.spec.*`: the file is named for neither, so it runs under this config alone:
//   bunx playwright test -c e2e/settings-browser.config.ts
const port = Number(process.env.SETTINGS_E2E_PORT ?? 5199);

export default defineConfig({
  testDir: ".",
  testMatch: ["settings-browser.pw.ts", "host-pressure.pw.ts"],
  workers: 1,
  timeout: 30_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  outputDir: "../test-results/settings-browser",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    headless: true,
    viewport: { width: 1200, height: 800 },
    trace: "retain-on-failure",
    // The row a search result lands on pulses, which a reduced-motion profile leaves out.
    contextOptions: { reducedMotion: "no-preference" },
    // A Chromium already on the machine, when Playwright's own revision is not installed there.
    launchOptions: process.env.SETTINGS_E2E_CHROMIUM ? { executablePath: process.env.SETTINGS_E2E_CHROMIUM } : {},
  },
  webServer: {
    command: `bunx vite --host 127.0.0.1 --port ${port} --strictPort`,
    cwd: "..",
    url: `http://127.0.0.1:${port}/`,
    reuseExistingServer: false,
    timeout: 120_000,
  },
});
