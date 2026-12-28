import { defineConfig } from "@playwright/test";

const url = `http://localhost:${process.env.LOOK_PORT}/pieces.html`;
export default defineConfig({
  testDir: ".",
  testMatch: "motion.look.ts",
  workers: 8,
  fullyParallel: true,
  timeout: 60_000,
  reporter: "line",
  // A real scale of 2, as on a Retina screen: emulating it rounds text to whole CSS pixels, which the screen does not.
  use: { baseURL: url, channel: "chromium", launchOptions: { args: ["--force-device-scale-factor=2"], ignoreDefaultArgs: ["--hide-scrollbars"] } },
  webServer: { command: "bunx vite --config look/vite.config.ts", cwd: `${import.meta.dirname}/..`, url },
});
