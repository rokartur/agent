import { defineConfig } from "@playwright/test";

// The keybinding editor's own browser tests: Settings → Keybindings (e2e/keys-settings-harness.ts), served by Vite's
// dev server from these sources, over a stubbed keybindings.json, in headless Chromium on a profile of its own. They
// check what only a browser shows: the recorder, the keys as caps, the command picker, Escape and an input method's
// composition. The app suite (playwright.config.ts) matches `*.e2e.ts` and vitest `*.test.*`: this file is named for
// neither, so it runs under this config alone:
//   bunx playwright test -c e2e/keys-settings-browser.config.ts
const port = Number(process.env.KEYS_E2E_PORT ?? 5198);

export default defineConfig({
  testDir: ".",
  testMatch: "keys-settings.pw.ts",
  workers: 1,
  timeout: 30_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  outputDir: "../test-results/keys-settings-browser",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    headless: true,
    viewport: { width: 1200, height: 900 },
    trace: "retain-on-failure",
    // A Chromium already on the machine, when Playwright's own revision is not installed there.
    launchOptions: process.env.KEYS_E2E_CHROMIUM ? { executablePath: process.env.KEYS_E2E_CHROMIUM } : {},
  },
  webServer: {
    command: `bunx vite --host 127.0.0.1 --port ${port} --strictPort`,
    cwd: "..",
    url: `http://127.0.0.1:${port}/`,
    reuseExistingServer: false,
    timeout: 120_000,
  },
});
