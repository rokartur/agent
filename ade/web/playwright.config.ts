import { defineConfig } from "@playwright/test";

// The suite drives the built app, a build with the `driver` feature (e2e/app.ts), one app per worker.
export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  // These use a touch browser and an HTTP origin instead of the packaged app.
  testIgnore: "**/mobile*.e2e.ts",
  workers: 1,
  timeout: 60_000,
  // The first web view of a run can take over 5 s to load its page on GitHub's Macs.
  expect: { timeout: process.env.CI ? 15_000 : 5_000 },
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
});
